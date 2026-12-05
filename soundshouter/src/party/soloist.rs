//! Spotify provider: playback through "Spotify Soloist", Spotify's official headless
//! Connect player for Linux (x86_64, aarch64, armv7), started with
//! `soloist --device-name Soundshouter --api-key ... --ws 127.0.0.1:9090`.
//!
//! Soloist's WebSocket API (JSON text frames, December 2026): commands are flat objects
//! `{"type": "command", "command": "play", "uri": "spotify:track:..."}`; accepted
//! control commands answer `{"type": "command_result", "command": "play"}`, errors
//! `{"type": "error", "message": "..."}` (only to the sender, no request ids). On
//! connect it sends `auth_state` and, when logged in, a `playback_state` snapshot;
//! afterwards events such as `track_changed`, `playback_changed`, `position_sync` and
//! `volume_changed`. The API has no authentication: bind it to 127.0.0.1 only.
//! Search and song details come from the Web API ([`super::spotify_web`]).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use log::{info, warn};
use rocket::tokio::{self, sync::mpsc, sync::oneshot};
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

use super::spotify_web::SpotifyWeb;
use super::{now_ms, MusicProvider, Playback, ProviderError, ProviderStatus, SearchPage, Track};

const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);

#[derive(Debug, Default, Clone)]
struct State {
    connected: bool,
    logged_in: bool,
    is_active: bool,
    device_name: Option<String>,
    status: String,
    item: Option<Track>,
    position_ms: u64,
    timestamp_ms: u64,
    speed: f64,
    volume: Option<u8>,
    /// what the song is played from (album, playlist), with its name
    context: Option<super::Playlist>,
}

struct Pending {
    command: String,
    reply: oneshot::Sender<Result<(), ProviderError>>,
    sent: Instant,
}

struct Cmd {
    msg: Value,
    reply: oneshot::Sender<Result<(), ProviderError>>,
}

pub struct Soloist {
    url: String,
    web: Arc<SpotifyWeb>,
    state: Arc<Mutex<State>>,
    tx: mpsc::UnboundedSender<Cmd>,
    rx: Mutex<Option<mpsc::UnboundedReceiver<Cmd>>>,
    process: Option<Arc<super::soloist_proc::SoloistProcess>>,
}

impl Soloist {
    pub fn new(url: &str, web: Arc<SpotifyWeb>) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        Soloist { url: url.to_string(), web, state: Arc::new(Mutex::new(State::default())), tx, rx: Mutex::new(Some(rx)), process: None }
    }

    /// soundshouter starts and watches the Soloist process itself.
    pub fn with_process(mut self, p: Option<Arc<super::soloist_proc::SoloistProcess>>) -> Self {
        self.process = p;
        self
    }

    async fn send(&self, msg: Value) -> Result<(), ProviderError> {
        if !self.state.lock().unwrap().connected {
            return Err(ProviderError::Unavailable(format!("Soloist ist unter {} nicht erreichbar", self.url)));
        }
        let (reply, rx) = oneshot::channel();
        self.tx.send(Cmd { msg, reply }).map_err(|_| ProviderError::Unavailable("Soloist-Verbindung beendet".into()))?;
        match tokio::time::timeout(COMMAND_TIMEOUT + Duration::from_secs(1), rx).await {
            Ok(Ok(r)) => r,
            _ => Err(ProviderError::Unavailable("Soloist antwortet nicht".into())),
        }
    }

    async fn command(&self, name: &str, extra: Value) -> Result<(), ProviderError> {
        let mut msg = json!({ "type": "command", "command": name });
        if let (Some(m), Some(e)) = (msg.as_object_mut(), extra.as_object()) {
            for (k, v) in e { m.insert(k.clone(), v.clone()); }
        }
        self.send(msg).await
    }
}

/// Keeps the connection up, reconnects with a growing pause.
async fn connection(url: String, state: Arc<Mutex<State>>, mut rx: mpsc::UnboundedReceiver<Cmd>) {
    let mut backoff = Duration::from_millis(500);
    let mut logged_failure = false;
    loop {
        match tokio_tungstenite::connect_async(url.as_str()).await {
            Ok((ws, _)) => {
                info!("party: connected to Spotify Soloist at {}", url);
                logged_failure = false;
                backoff = Duration::from_millis(500);
                state.lock().unwrap().connected = true;
                let (mut sink, mut stream) = ws.split();
                let mut pending: VecDeque<Pending> = VecDeque::new();
                let mut check = tokio::time::interval(Duration::from_millis(500));
                loop {
                    tokio::select! {
                        msg = stream.next() => match msg {
                            Some(Ok(Message::Text(text))) => {
                                if let Ok(v) = serde_json::from_str::<Value>(&text) { handle(&v, &state, &mut pending); }
                            }
                            Some(Ok(Message::Ping(p))) => { let _ = sink.send(Message::Pong(p)).await; }
                            Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                            Some(Ok(_)) => {}
                        },
                        cmd = rx.recv() => match cmd {
                            Some(Cmd { msg, reply }) => {
                                let command = msg["command"].as_str().unwrap_or("").to_string();
                                if sink.send(Message::Text(msg.to_string())).await.is_err() {
                                    let _ = reply.send(Err(ProviderError::Unavailable("Soloist-Verbindung unterbrochen".into())));
                                    break;
                                }
                                pending.push_back(Pending { command, reply, sent: Instant::now() });
                            }
                            None => return,
                        },
                        _ = check.tick() => {
                            while pending.front().is_some_and(|p| p.sent.elapsed() > COMMAND_TIMEOUT) {
                                let p = pending.pop_front().unwrap();
                                let _ = p.reply.send(Err(ProviderError::Unavailable(format!("Soloist: keine Antwort auf {}", p.command))));
                            }
                        }
                    }
                }
                for p in pending.drain(..) {
                    let _ = p.reply.send(Err(ProviderError::Unavailable("Soloist-Verbindung unterbrochen".into())));
                }
                *state.lock().unwrap() = State::default();
                warn!("party: connection to Spotify Soloist lost");
            }
            Err(e) => {
                if !logged_failure {
                    warn!("party: Spotify Soloist not reachable at {}: {} (retrying)", url, e);
                    logged_failure = true;
                }
            }
        }
        // commands that came in while disconnected fail right away
        while let Ok(Cmd { reply, .. }) = rx.try_recv() {
            let _ = reply.send(Err(ProviderError::Unavailable("Soloist ist nicht verbunden".into())));
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(10));
    }
}

fn set_position(st: &mut State, p: &Value) {
    st.position_ms = p["position_ms"].as_u64().unwrap_or(0);
    st.timestamp_ms = p["timestamp_ms"].as_u64().unwrap_or_else(now_ms);
    st.speed = p["speed"].as_f64().unwrap_or(0.0);
}

/// Applies one message of Soloist to the state.
fn handle(v: &Value, state: &Mutex<State>, pending: &mut VecDeque<Pending>) {
    let mut st = state.lock().unwrap();
    match v["type"].as_str().unwrap_or("") {
        "auth_state" => {
            st.logged_in = v["logged_in"].as_bool().unwrap_or(false);
            st.is_active = v["is_active"].as_bool().unwrap_or(false);
            st.device_name = v["device_name"].as_str().map(str::to_string);
        }
        "playback_state" => {
            st.status = v["status"].as_str().unwrap_or("idle").to_string();
            st.item = parse_entity(&v["item"]);
            st.context = parse_context(&v["context"]);
            set_position(&mut st, &v["position"]);
            st.volume = v["volume"].as_u64().map(|x| x.min(100) as u8);
            if let Some(a) = v["is_active"].as_bool() { st.is_active = a; }
        }
        "track_changed" => st.item = parse_entity(&v["item"]),
        "context_changed" => st.context = parse_context(&v["context"]),
        "playback_changed" => st.status = v["status"].as_str().unwrap_or("idle").to_string(),
        "position_sync" => set_position(&mut st, &v["position"]),
        "volume_changed" => st.volume = v["volume"].as_u64().map(|x| x.min(100) as u8),
        "device_changed" => {
            st.is_active = v["is_active"].as_bool().unwrap_or(false);
            if let Some(n) = v["device_name"].as_str() { st.device_name = Some(n.to_string()); }
        }
        "command_result" => {
            let name = v["command"].as_str().unwrap_or("");
            if let Some(i) = pending.iter().position(|p| p.command == name) {
                let p = pending.remove(i).unwrap();
                let _ = p.reply.send(Ok(()));
            }
        }
        "error" => {
            if let Some(p) = pending.pop_front() {
                let msg = v["message"].as_str().unwrap_or("Fehler").to_string();
                let err = if msg.contains("authentication") {
                    ProviderError::NotConfigured("Soloist ist nicht bei Spotify angemeldet".into())
                } else {
                    ProviderError::Failed(format!("Soloist: {}", msg))
                };
                let _ = p.reply.send(Err(err));
            }
        }
        _ => {}
    }
}

/// The context entity of a playlist (Spotify's own mixes have no Web API access, but
/// Soloist knows their names).
pub fn parse_context(v: &Value) -> Option<super::Playlist> {
    let uri = v["uri"].as_str().filter(|u| u.starts_with("spotify:playlist:"))?;
    let d = &v["decorations"];
    let name = d["identity"]["name"].as_str().filter(|n| !n.is_empty())?;
    let covers = d["visual_identity"]["cover"].as_array();
    let image = covers.and_then(|c| c.iter().find(|x| x["size"] == "default").or(c.first()))
        .and_then(|x| x["url"].as_str()).map(str::to_string);
    let owner = d["creators"].as_array().and_then(|c| c.first())
        .and_then(|c| c["entity"]["decorations"]["identity"]["name"].as_str()).map(str::to_string);
    Some(super::Playlist { uri: uri.into(), name: name.into(), owner, tracks: None, image_url: image,
                           link: uri.strip_prefix("spotify:playlist:").map(|id| format!("https://open.spotify.com/playlist/{}", id)) })
}

/// A Soloist entity (`decorations.*`) as a track; None for no entity, ads etc.
pub fn parse_entity(v: &Value) -> Option<Track> {
    let uri = v["uri"].as_str().filter(|u| !u.is_empty())?;
    if !matches!(v["entity_type"].as_str(), Some("track") | Some("episode")) { return None; }
    let d = &v["decorations"];
    let name = |e: &Value| e["decorations"]["identity"]["name"].as_str().map(str::to_string);
    let artists: Vec<String> = d["creators"].as_array().map(|a| a.iter().filter_map(|c| name(&c["entity"])).collect()).unwrap_or_default();
    let covers = d["visual_identity"]["cover"].as_array();
    let image = covers.and_then(|c| c.iter().find(|x| x["size"] == "default").or(c.first()))
        .and_then(|x| x["url"].as_str()).map(str::to_string);
    let link = uri.strip_prefix("spotify:track:").map(|id| format!("https://open.spotify.com/track/{}", id));
    Some(Track {
        uri: uri.to_string(),
        title: d["identity"]["name"].as_str().unwrap_or("?").to_string(),
        artist: artists.join(", "),
        album: name(&d["parent"]["entity"]).unwrap_or_default(),
        image_url: image,
        duration_ms: d["playback"]["duration_ms"].as_u64().unwrap_or(0) as u32,
        link,
    })
}

#[rocket::async_trait]
impl MusicProvider for Soloist {
    fn id(&self) -> &'static str { "spotify" }
    fn label(&self) -> &'static str { "Spotify" }
    fn accepts(&self, uri: &str) -> bool { uri.starts_with("spotify:track:") }

    fn start(&self) {
        if let Some(rx) = self.rx.lock().unwrap().take() {
            if let Some(p) = &self.process { tokio::spawn(p.clone().run()); }
            tokio::spawn(connection(self.url.clone(), self.state.clone(), rx));
        }
    }

    async fn status(&self) -> ProviderStatus {
        let st = self.state.lock().unwrap().clone();
        let search = self.web.has_credentials().await;
        let process = self.process.as_ref().map(|p| p.info());
        let message = if !st.connected {
            match process.filter(|p| p.state != "running") {
                Some(p) => Some(p.message),
                None if self.process.is_some() => Some("Soloist startet, Verbindung wird aufgebaut …".into()),
                None => Some(format!("Spotify Soloist ist unter {} nicht erreichbar. Läuft soloist mit --ws?", self.url)),
            }
        } else if !st.logged_in {
            Some(format!("Soloist läuft, ist aber nicht angemeldet: In der Spotify-App einmal das Gerät „{}“ auswählen.",
                         st.device_name.as_deref().unwrap_or("Soundshouter")))
        } else if !search {
            Some("Für die Suche fehlen Client-ID und Client-Secret der Spotify-App.".into())
        } else { None };
        ProviderStatus { connected: st.connected, ready: st.connected && st.logged_in, search, message }
    }

    async fn search(&self, query: &str, offset: u32) -> Result<SearchPage, ProviderError> { self.web.search(query, offset).await }
    async fn track(&self, uri: &str) -> Result<Track, ProviderError> { self.web.track(uri).await }
    async fn album(&self, uri: &str) -> Result<super::AlbumPage, ProviderError> { self.web.album(uri).await }
    async fn artist(&self, uri: &str) -> Result<super::ArtistPage, ProviderError> { self.web.artist(uri).await }

    async fn playback(&self) -> Result<Option<Playback>, ProviderError> {
        let st = self.state.lock().unwrap().clone();
        if !st.connected { return Err(ProviderError::Unavailable(format!("Soloist ist unter {} nicht erreichbar", self.url))); }
        let Some(track) = st.item else { return Ok(None) };
        let elapsed = now_ms().saturating_sub(st.timestamp_ms) as f64 * st.speed;
        let mut pos = st.position_ms + elapsed.max(0.0) as u64;
        if track.duration_ms > 0 { pos = pos.min(track.duration_ms as u64); }
        Ok(Some(Playback { track, position_ms: pos as u32, playing: matches!(st.status.as_str(), "playing" | "buffering"), volume: st.volume }))
    }

    async fn play(&self, uri: &str) -> Result<(), ProviderError> {
        if !self.state.lock().unwrap().is_active {
            // make this device the active Spotify Connect device first
            let _ = self.command("activate", json!({})).await;
        }
        self.command("play", json!({ "uri": uri })).await
    }
    async fn pause(&self) -> Result<(), ProviderError> { self.command("pause", json!({})).await }
    async fn resume(&self) -> Result<(), ProviderError> { self.command("play", json!({})).await }
    async fn skip(&self) -> Result<(), ProviderError> { self.command("skip_next", json!({})).await }
    async fn set_volume(&self, percent: u8) -> Result<(), ProviderError> {
        self.command("set_volume", json!({ "volume": percent.min(100) })).await
    }
    async fn playlists(&self, query: Option<&str>) -> Result<Vec<super::Playlist>, ProviderError> {
        match query.map(str::trim).filter(|q| !q.is_empty()) {
            Some(q) => self.web.search_playlists(q).await,
            None => self.web.my_playlists().await,
        }
    }
    async fn playlist(&self, input: &str) -> Result<super::Playlist, ProviderError> { self.web.playlist(input).await }
    fn playing_context(&self) -> Option<super::Playlist> { self.state.lock().unwrap().context.clone() }
    fn player_process(&self) -> Option<super::soloist_proc::PlayerProcess> { self.process.as_ref().map(|p| p.info()) }
    fn restart_player(&self) -> bool {
        match &self.process { Some(p) => { p.restart(); true } None => false }
    }
}

#[cfg(test)]
mod tests {
    //! Against a mock Soloist WebSocket server.
    use super::*;
    use crate::party::secrets::Secrets;
    use crate::test_util::TestDb;
    use rocket::tokio::net::TcpListener;

    fn entity(uri: &str, name: &str) -> Value {
        json!({ "uri": uri, "entity_type": "track", "decorations": {
            "identity": { "name": name },
            "visual_identity": { "cover": [{ "url": "https://i/small", "size": "small" }, { "url": "https://i/default", "size": "default" }] },
            "parent": { "entity": { "uri": "spotify:album:a", "entity_type": "album", "decorations": { "identity": { "name": "Das Album" } } } },
            "creators": [{ "entity": { "uri": "spotify:artist:1", "entity_type": "artist", "decorations": { "identity": { "name": "Künstlerin" } } } }],
            "playback": { "duration_ms": 200000 } } })
    }

    /// Mock: logged in, answers commands, reports a track change after `play`.
    /// Every received command is sent to the returned channel.
    async fn mock() -> (String, mpsc::UnboundedReceiver<Value>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (seen_tx, seen_rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let seen = seen_tx.clone();
                tokio::spawn(async move {
                    let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
                    let send = |v: Value| Message::Text(v.to_string());
                    ws.send(send(json!({"type": "auth_state", "logged_in": true, "is_active": false, "device_name": "Soundshouter"}))).await.unwrap();
                    ws.send(send(json!({"type": "playback_state", "status": "paused", "item": entity("spotify:track:old", "Alt"),
                        "position": {"position_ms": 1000, "timestamp_ms": now_ms(), "speed": 0.0}, "volume": 60, "is_active": false}))).await.unwrap();
                    while let Some(Ok(Message::Text(t))) = ws.next().await {
                        let v: Value = serde_json::from_str(&t).unwrap();
                        let _ = seen.send(v.clone());
                        let cmd = v["command"].as_str().unwrap_or("").to_string();
                        if cmd == "seek" {
                            ws.send(send(json!({"type": "error", "message": "missing field position_ms"}))).await.unwrap();
                            continue;
                        }
                        ws.send(send(json!({"type": "command_result", "command": cmd}))).await.unwrap();
                        if cmd == "play" {
                            if let Some(uri) = v["uri"].as_str() {
                                ws.send(send(json!({"type": "track_changed", "item": entity(uri, "Neu")}))).await.unwrap();
                            }
                            ws.send(send(json!({"type": "playback_changed", "status": "playing"}))).await.unwrap();
                            ws.send(send(json!({"type": "position_sync", "position": {"position_ms": 0, "timestamp_ms": now_ms(), "speed": 1.0}}))).await.unwrap();
                        }
                        if cmd == "set_volume" {
                            ws.send(send(json!({"type": "volume_changed", "volume": v["volume"]}))).await.unwrap();
                        }
                    }
                });
            }
        });
        (format!("ws://{}", addr), seen_rx)
    }

    async fn wait_connected(s: &Soloist) {
        for _ in 0..100 {
            if s.playback().await.is_ok_and(|p| p.is_some()) { return; }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("not connected");
    }

    #[rocket::async_test]
    async fn plays_and_follows_events() {
        let db = TestDb::new();
        let (url, mut seen) = mock().await;
        let web = Arc::new(SpotifyWeb::new(Arc::new(Secrets::new([0; 32], &db.uri))));
        let s = Soloist::new(&url, web);
        s.start();
        wait_connected(&s).await;

        let p = s.playback().await.unwrap().unwrap();
        assert_eq!((p.track.title.as_str(), p.playing, p.position_ms, p.volume), ("Alt", false, 1000, Some(60)));
        assert_eq!(p.track.artist, "Künstlerin");
        assert_eq!(p.track.album, "Das Album");
        assert_eq!(p.track.image_url.as_deref(), Some("https://i/default"));
        let st = s.status().await;
        assert!(st.connected && st.ready && !st.search, "{:?}", st);

        s.play("spotify:track:neu").await.unwrap();
        // not active yet: activate first, then play
        assert_eq!(seen.recv().await.unwrap(), json!({"type": "command", "command": "activate"}));
        assert_eq!(seen.recv().await.unwrap(), json!({"type": "command", "command": "play", "uri": "spotify:track:neu"}));
        tokio::time::sleep(Duration::from_millis(100)).await;
        let p = s.playback().await.unwrap().unwrap();
        assert_eq!((p.track.uri.as_str(), p.playing), ("spotify:track:neu", true));
        assert_eq!(p.track.link.as_deref(), Some("https://open.spotify.com/track/neu"));

        s.set_volume(150).await.unwrap();
        assert_eq!(seen.recv().await.unwrap()["volume"], 100);
        s.pause().await.unwrap();
        assert_eq!(seen.recv().await.unwrap()["command"], "pause");
        s.resume().await.unwrap();
        assert_eq!(seen.recv().await.unwrap(), json!({"type": "command", "command": "play"}));
        s.skip().await.unwrap();
        assert_eq!(seen.recv().await.unwrap()["command"], "skip_next");
        // errors reach the sender
        assert!(matches!(s.command("seek", json!({})).await, Err(ProviderError::Failed(m)) if m.contains("position_ms")));
    }

    #[rocket::async_test]
    async fn unreachable_player_is_reported() {
        let db = TestDb::new();
        let port = crate::test_util::free_port();
        let web = Arc::new(SpotifyWeb::new(Arc::new(Secrets::new([0; 32], &db.uri))));
        let s = Soloist::new(&format!("ws://127.0.0.1:{}", port), web);
        s.start();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(matches!(s.playback().await, Err(ProviderError::Unavailable(_))));
        assert!(matches!(s.play("spotify:track:x").await, Err(ProviderError::Unavailable(_))));
        let st = s.status().await;
        assert!(!st.connected && st.message.unwrap().contains("nicht erreichbar"));
    }

    #[test]
    fn playlist_names_come_from_the_context() {
        let ctx = json!({"uri": "spotify:playlist:37i9dQZF1EIx", "entity_type": "playlist", "decorations": {
            "identity": {"name": "Daily Mix 1"}, "visual_identity": {"cover": [{"url": "https://i/mix", "size": "default"}]}}});
        let p = parse_context(&ctx).unwrap();
        assert_eq!((p.name.as_str(), p.image_url.as_deref()), ("Daily Mix 1", Some("https://i/mix")));
        assert!(parse_context(&json!({"uri": "spotify:album:x", "decorations": {"identity": {"name": "A"}}})).is_none());
    }

    #[test]
    fn entities_that_are_no_songs_are_ignored() {
        assert!(parse_entity(&json!({"uri": "", "entity_type": ""})).is_none());
        assert!(parse_entity(&json!({"uri": "spotify:ad:1", "entity_type": "ad"})).is_none());
        assert_eq!(parse_entity(&entity("spotify:track:x", "X")).unwrap().duration_ms, 200000);
    }
}
