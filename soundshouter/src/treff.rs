//! "Treffpunkt": WebSocket relay for the hidden jump'n'run in the web app (easter egg).
//!
//! Clients connect to `/api/v1/treff/ws?room=<name>`. Every text message a client sends
//! is forwarded unchanged to all *other* clients in the same room; nothing is stored.
//! The game sends `{"t":"p","id":"…","d":{…}}` every 100 ms and `{"t":"bye","id":"…"}`
//! when it leaves.
//!
//! Limits, so the relay cannot be abused as a free message bus:
//! * a message is at most [`MAX_MESSAGE`] bytes, must be a JSON object with string
//!   fields `t` and `id`, and a connection cannot change its `id`,
//! * a connection may send [`RATE_PER_SEC`] messages per second (burst [`BURST`]),
//! * at most [`MAX_PLAYERS`] connections per room and [`MAX_ROOMS`] rooms.
//!
//! Rejected messages are dropped; a connection that keeps sending them is closed.
//!
//! Speaker blocks in the game play a sound on the server via
//! `POST /api/v1/treff/play/<id>?room=<name>`: like `POST /play/<id>`, but limited to one
//! sound per room within `[treff] sound_cooldown_secs` (default 10 s) so a game at the
//! LAN does not turn into noise. The normal SHOUT buttons are not affected.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rocket::futures::{SinkExt, StreamExt};
use rocket::http::{Header, Status};
use rocket::request::Request;
use rocket::serde::json::Json;
use rocket::tokio::sync::broadcast;
use rocket::{get, post, State};
use rocket_ws as ws;

use crate::config::Config;
use crate::queue::QueuePublisher;

/// Room used when the client does not name one.
pub const DEFAULT_ROOM: &str = "soundshouter";
/// Maximum size of one message in bytes.
pub const MAX_MESSAGE: usize = 1024;
/// Maximum connections per room.
pub const MAX_PLAYERS: usize = 16;
/// Maximum number of rooms at the same time.
pub const MAX_ROOMS: usize = 64;
/// Sustained messages per second and connection (the game sends 10).
pub const RATE_PER_SEC: f64 = 20.0;
/// Messages a connection may send at once before the rate applies.
pub const BURST: f64 = 40.0;
const MAX_ROOM_NAME: usize = 40;
const MAX_ID: usize = 32;
/// Rejected messages after which a connection is closed.
const MAX_STRIKES: u32 = 100;
/// Messages buffered per room; slow receivers skip old positions instead of blocking.
const CHANNEL: usize = 256;
/// Upper bound for remembered sound cooldowns (one per room).
const MAX_COOLDOWNS: usize = 1024;

#[derive(Clone)]
struct Envelope {
    from: u64,
    text: Arc<str>,
}

struct Room {
    tx: broadcast::Sender<Envelope>,
    members: usize,
}

#[derive(Default)]
struct Inner {
    rooms: Mutex<HashMap<String, Room>>,
    next_id: AtomicU64,
    /// time of the last game sound per room
    sounds: Mutex<HashMap<String, Instant>>,
}

/// All rooms. Cheap to clone, managed by Rocket.
#[derive(Clone, Default)]
pub struct Relay(Arc<Inner>);

#[derive(Debug, PartialEq)]
pub enum JoinError {
    RoomFull,
    TooManyRooms,
}

#[derive(Debug, PartialEq)]
pub enum Reject {
    TooLarge,
    TooFast,
    Invalid,
}

/// Normalizes the room name from the query: trimmed, at most 40 characters, no control
/// characters, `soundshouter` if empty.
pub fn room_name(raw: Option<&str>) -> String {
    let name: String = raw.unwrap_or("").trim().chars()
        .filter(|c| !c.is_control()).take(MAX_ROOM_NAME).collect();
    if name.is_empty() { DEFAULT_ROOM.to_string() } else { name }
}

impl Relay {
    /// Enters a room; leaving happens when the returned [`Member`] is dropped.
    pub fn join(&self, room: &str) -> Result<Member, JoinError> {
        let mut rooms = self.0.rooms.lock().unwrap();
        if !rooms.contains_key(room) && rooms.len() >= MAX_ROOMS {
            return Err(JoinError::TooManyRooms);
        }
        let r = rooms.entry(room.to_string())
            .or_insert_with(|| Room { tx: broadcast::channel(CHANNEL).0, members: 0 });
        if r.members >= MAX_PLAYERS {
            return Err(JoinError::RoomFull);
        }
        r.members += 1;
        Ok(Member {
            relay: self.clone(),
            room: room.to_string(),
            id: self.0.next_id.fetch_add(1, Ordering::Relaxed),
            tx: r.tx.clone(),
            rx: r.tx.subscribe(),
            bucket: Bucket::new(Instant::now()),
            peer_id: None,
        })
    }

    /// Claims the room's sound slot: `Err(time left)` while the cooldown is running.
    pub fn reserve_sound(&self, room: &str, now: Instant, cooldown: Duration) -> Result<(), Duration> {
        if cooldown.is_zero() {
            return Ok(());
        }
        let mut sounds = self.0.sounds.lock().unwrap();
        sounds.retain(|_, at| now.saturating_duration_since(*at) < cooldown);
        if let Some(at) = sounds.get(room) {
            return Err(cooldown - now.saturating_duration_since(*at));
        }
        if sounds.len() >= MAX_COOLDOWNS {
            return Err(cooldown);
        }
        sounds.insert(room.to_string(), now);
        Ok(())
    }

    /// Gives the slot back (the sound could not be played).
    pub fn release_sound(&self, room: &str) {
        self.0.sounds.lock().unwrap().remove(room);
    }

    /// Number of connections in a room.
    #[cfg(test)]
    pub fn players(&self, room: &str) -> usize {
        self.0.rooms.lock().unwrap().get(room).map_or(0, |r| r.members)
    }

    /// Number of rooms with at least one connection.
    #[cfg(test)]
    pub fn rooms(&self) -> usize {
        self.0.rooms.lock().unwrap().len()
    }
}

/// Token bucket for the message rate.
struct Bucket {
    tokens: f64,
    last: Instant,
}

impl Bucket {
    fn new(now: Instant) -> Self {
        Bucket { tokens: BURST, last: now }
    }

    fn take(&mut self, now: Instant) -> bool {
        let dt = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + dt * RATE_PER_SEC).min(BURST);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

/// One connection in a room.
pub struct Member {
    relay: Relay,
    room: String,
    id: u64,
    tx: broadcast::Sender<Envelope>,
    rx: broadcast::Receiver<Envelope>,
    bucket: Bucket,
    /// the game's player id, taken from the first accepted message
    peer_id: Option<String>,
}

impl Member {
    /// Checks a message from this connection and forwards it to the others in the room.
    pub fn accept(&mut self, text: &str, now: Instant) -> Result<(), Reject> {
        if text.len() > MAX_MESSAGE {
            return Err(Reject::TooLarge);
        }
        if !self.bucket.take(now) {
            return Err(Reject::TooFast);
        }
        let v: serde_json::Value = serde_json::from_str(text).map_err(|_| Reject::Invalid)?;
        let kind = v.get("t").and_then(|t| t.as_str()).ok_or(Reject::Invalid)?;
        let id = v.get("id").and_then(|i| i.as_str()).ok_or(Reject::Invalid)?;
        if !v.is_object() || kind.is_empty() || id.is_empty() || id.len() > MAX_ID {
            return Err(Reject::Invalid);
        }
        match &self.peer_id {
            Some(known) if known != id => return Err(Reject::Invalid),
            Some(_) => {}
            None => self.peer_id = Some(id.to_string()),
        }
        // no receivers is fine (alone in the room)
        let _ = self.tx.send(Envelope { from: self.id, text: Arc::from(text) });
        Ok(())
    }

    /// Next message from another connection in the room; `None` when the room is gone.
    /// Messages missed because this receiver was too slow are skipped.
    pub async fn recv(&mut self) -> Option<Arc<str>> {
        loop {
            match self.rx.recv().await {
                Ok(env) if env.from == self.id => continue,
                Ok(env) => return Some(env.text),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

impl Drop for Member {
    fn drop(&mut self) {
        // tell the others right away instead of letting them wait for the timeout
        if let Some(id) = &self.peer_id {
            let bye = serde_json::json!({ "t": "bye", "id": id }).to_string();
            let _ = self.tx.send(Envelope { from: self.id, text: Arc::from(bye) });
        }
        let mut rooms = self.relay.0.rooms.lock().unwrap();
        if let Some(r) = rooms.get_mut(&self.room) {
            r.members = r.members.saturating_sub(1);
            if r.members == 0 {
                rooms.remove(&self.room);
            }
        }
    }
}

/// WebSocket of the hidden jump'n'run. Answers 503 if the room or the relay is full.
#[get("/treff/ws?<room>")]
pub fn treff_ws(socket: ws::WebSocket, room: Option<&str>, relay: &State<Relay>)
    -> Result<ws::Channel<'static>, Status> {
    let room = room_name(room);
    let mut member = relay.join(&room).map_err(|_| Status::ServiceUnavailable)?;
    let mut config = ws::Config::default();
    // the payload limit is checked per message in `accept`; this just stops huge frames early
    config.max_message_size = Some(4 * MAX_MESSAGE);
    config.max_frame_size = Some(4 * MAX_MESSAGE);
    let socket = socket.config(config);

    Ok(socket.channel(move |mut stream| Box::pin(async move {
        let mut strikes = 0u32;
        loop {
            rocket::tokio::select! {
                incoming = stream.next() => match incoming {
                    Some(Ok(ws::Message::Text(text))) => {
                        if member.accept(&text, Instant::now()).is_err() {
                            strikes += 1;
                            if strikes > MAX_STRIKES { break; }
                        }
                    }
                    Some(Ok(ws::Message::Close(_))) | Some(Err(_)) | None => break,
                    Some(Ok(_)) => {} // binary is ignored, ping/pong is answered by tungstenite
                },
                outgoing = member.recv() => match outgoing {
                    Some(text) => stream.send(ws::Message::Text(text.to_string())).await?,
                    None => break,
                },
            }
        }
        drop(member);
        Ok(())
    })))
}

/// Why a game sound was not played.
#[derive(Debug, PartialEq)]
pub enum SoundError {
    /// `[treff] sounds = false`
    Disabled,
    /// an admin paused playback
    Paused,
    /// another sound in this room was played recently; seconds until the next one
    Cooldown(u64),
    Queue(String),
}

impl<'r> rocket::response::Responder<'r, 'static> for SoundError {
    fn respond_to(self, req: &'r Request<'_>) -> rocket::response::Result<'static> {
        let (status, body) = match &self {
            SoundError::Disabled => (Status::Forbidden, serde_json::json!({ "error": "game sounds are disabled" })),
            SoundError::Paused => (Status::ServiceUnavailable, serde_json::json!({ "error": "paused" })),
            SoundError::Cooldown(s) => (Status::TooManyRequests, serde_json::json!({ "error": "cooldown", "retry_after": s })),
            SoundError::Queue(m) => {
                log::error!("{}", m);
                (Status::ServiceUnavailable, serde_json::json!({ "error": "could not queue sound" }))
            }
        };
        let mut res = rocket::Response::build_from(Json(body).respond_to(req)?);
        res.status(status);
        if let SoundError::Cooldown(s) = self {
            res.header(Header::new("Retry-After", s.to_string()));
        }
        res.ok()
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/treff/play/{id}",
    params(
        ("id" = u32, Path, description = "sound id", minimum = 1),
        ("room" = Option<String>, Query, description = "game room, default soundshouter")
    ),
    responses(
        (status = OK, description = "Sound queued (from the hidden jump'n'run)"),
        (status = 403, description = "Game sounds are disabled in config.toml"),
        (status = 429, description = "Cooldown of the room is running, see Retry-After"),
        (status = 503, description = "Couldn't put the sound in queue")
    )
)]
#[post("/treff/play/<id>?<room>")]
pub async fn treff_play(id: u32, room: Option<&str>, relay: &State<Relay>, config: &State<Config>,
                        queue: &State<QueuePublisher>, db: crate::db::Db, nick: crate::leaderboard::Nick,
                        ip: Option<std::net::IpAddr>, limiter: &State<crate::leaderboard::Limiter>,
                        events: &State<crate::events::Events>,
                        control: &State<std::sync::Arc<crate::control::Control>>) -> Result<Json<u32>, SoundError> {
    let settings = config.treff();
    if !settings.sounds {
        return Err(SoundError::Disabled);
    }
    if control.is_paused() {
        return Err(SoundError::Paused);
    }
    if crate::sounds_admin::is_hidden(&db, id).await {
        return Err(SoundError::Disabled);
    }
    let room = room_name(room);
    let cooldown = Duration::from_secs(settings.sound_cooldown_secs);
    relay.reserve_sound(&room, Instant::now(), cooldown)
        .map_err(|left| SoundError::Cooldown(left.as_secs_f64().ceil() as u64))?;
    if let Err(e) = queue.publish(id).await {
        relay.release_sound(&room);
        return Err(SoundError::Queue(format!("could not queue sound {} from the game: {}", id, e)));
    }
    crate::events::announce(&db, events, limiter, ip, id, &nick, "game").await;
    Ok(Json(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn p(id: &str) -> String {
        format!(r#"{{"t":"p","id":"{}","d":{{"rx":150,"y":100,"n":"Jo"}}}}"#, id)
    }

    async fn next(m: &mut Member) -> Option<String> {
        rocket::tokio::time::timeout(Duration::from_millis(200), m.recv()).await
            .ok().flatten().map(|t| t.to_string())
    }

    #[test]
    fn room_names_are_normalized() {
        assert_eq!(room_name(None), "soundshouter");
        assert_eq!(room_name(Some("   ")), "soundshouter");
        assert_eq!(room_name(Some(" büro ")), "büro");
        assert_eq!(room_name(Some("a\nb\u{0}c")), "abc");
        assert_eq!(room_name(Some(&"x".repeat(100))).len(), 40);
    }

    #[rocket::async_test]
    async fn forwards_to_others_in_the_same_room_only() {
        let relay = Relay::default();
        let mut a = relay.join("r1").unwrap();
        let mut b = relay.join("r1").unwrap();
        let mut c = relay.join("r2").unwrap();
        assert_eq!(relay.players("r1"), 2);
        assert_eq!(relay.players("r2"), 1);

        a.accept(&p("aaa"), Instant::now()).unwrap();
        assert_eq!(next(&mut b).await.as_deref(), Some(p("aaa").as_str()));
        assert_eq!(next(&mut a).await, None, "no echo to the sender");
        assert_eq!(next(&mut c).await, None, "other rooms see nothing");
    }

    #[rocket::async_test]
    async fn rejects_large_invalid_and_spoofed_messages() {
        let relay = Relay::default();
        let mut a = relay.join("r").unwrap();
        let mut b = relay.join("r").unwrap();
        let now = Instant::now();
        let big = format!(r#"{{"t":"p","id":"aaa","d":"{}"}}"#, "x".repeat(MAX_MESSAGE));
        assert_eq!(a.accept(&big, now), Err(Reject::TooLarge));
        assert_eq!(a.accept("hallo", now), Err(Reject::Invalid));
        assert_eq!(a.accept("[1,2]", now), Err(Reject::Invalid));
        assert_eq!(a.accept(r#"{"t":"p"}"#, now), Err(Reject::Invalid));
        a.accept(&p("aaa"), now).unwrap();
        assert_eq!(a.accept(&p("bbb"), now), Err(Reject::Invalid), "id is fixed per connection");
        assert_eq!(next(&mut b).await.as_deref(), Some(p("aaa").as_str()));
        assert_eq!(next(&mut b).await, None);
    }

    #[test]
    fn limits_the_message_rate() {
        let relay = Relay::default();
        let mut a = relay.join("r").unwrap();
        let t0 = Instant::now();
        let sent = (0..100).filter(|_| a.accept(&p("aaa"), t0).is_ok()).count();
        assert_eq!(sent, BURST as usize);
        assert_eq!(a.accept(&p("aaa"), t0), Err(Reject::TooFast));
        // one second later there are RATE_PER_SEC new tokens
        let t1 = t0 + Duration::from_secs(1);
        let sent = (0..100).filter(|_| a.accept(&p("aaa"), t1).is_ok()).count();
        assert_eq!(sent, RATE_PER_SEC as usize);
        // the game's 10 messages per second always pass
        let mut b = relay.join("r").unwrap();
        for i in 0..600 {
            assert!(b.accept(&p("bbb"), t0 + Duration::from_millis(100 * i)).is_ok());
        }
    }

    #[test]
    fn limits_players_and_rooms_and_cleans_up() {
        let relay = Relay::default();
        let full: Vec<_> = (0..MAX_PLAYERS).map(|_| relay.join("voll").unwrap()).collect();
        assert_eq!(relay.join("voll").err(), Some(JoinError::RoomFull));
        drop(full);
        assert_eq!(relay.players("voll"), 0);
        assert_eq!(relay.rooms(), 0, "empty rooms are removed");

        let many: Vec<_> = (0..MAX_ROOMS).map(|i| relay.join(&format!("raum{}", i)).unwrap()).collect();
        assert_eq!(relay.join("noch einer").err(), Some(JoinError::TooManyRooms));
        assert!(relay.join("raum0").is_ok(), "existing rooms can still be joined");
        drop(many);
        assert_eq!(relay.rooms(), 0);
    }

    #[test]
    fn sound_cooldown_is_per_room() {
        let relay = Relay::default();
        let cd = Duration::from_secs(10);
        let t0 = Instant::now();
        assert_eq!(relay.reserve_sound("a", t0, cd), Ok(()));
        assert_eq!(relay.reserve_sound("a", t0 + Duration::from_secs(4), cd), Err(Duration::from_secs(6)));
        assert_eq!(relay.reserve_sound("b", t0 + Duration::from_secs(4), cd), Ok(()), "other rooms are independent");
        assert_eq!(relay.reserve_sound("a", t0 + Duration::from_secs(10), cd), Ok(()));
        // a failed play gives the slot back
        relay.release_sound("b");
        assert_eq!(relay.reserve_sound("b", t0 + Duration::from_secs(5), cd), Ok(()));
        // 0 = no cooldown
        assert_eq!(relay.reserve_sound("a", t0 + Duration::from_secs(11), Duration::ZERO), Ok(()));
        assert_eq!(relay.reserve_sound("a", t0 + Duration::from_secs(11), Duration::ZERO), Ok(()));
    }

    #[rocket::async_test]
    async fn says_bye_when_a_player_leaves() {
        let relay = Relay::default();
        let mut a = relay.join("r").unwrap();
        let mut b = relay.join("r").unwrap();
        a.accept(&p("aaa"), Instant::now()).unwrap();
        assert!(next(&mut b).await.is_some());
        drop(a);
        assert_eq!(next(&mut b).await.as_deref(), Some(r#"{"id":"aaa","t":"bye"}"#));
    }

    /// Real server, real WebSocket clients.
    mod websocket {
        use super::super::*;
        use crate::test_util::free_port;
        use rocket::futures::{SinkExt, StreamExt};
        use std::time::Duration;
        use tokio_tungstenite::tungstenite::Message;

        async fn start() -> (u16, Relay) {
            let port = free_port();
            let relay = Relay::default();
            let figment = rocket::Config::figment()
                .merge(("port", port))
                .merge(("log_level", "off"));
            let rocket = rocket::custom(figment)
                .manage(relay.clone())
                .mount("/api/v1", rocket::routes![treff_ws]);
            rocket::tokio::spawn(rocket.launch());
            for _ in 0..100 {
                if rocket::tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
                    return (port, relay);
                }
                rocket::tokio::time::sleep(Duration::from_millis(20)).await;
            }
            panic!("server did not start");
        }

        type Ws = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<rocket::tokio::net::TcpStream>>;

        async fn connect(port: u16, room: &str) -> Ws {
            let url = format!("ws://127.0.0.1:{}/api/v1/treff/ws?room={}", port, room);
            tokio_tungstenite::connect_async(url).await.expect("connect").0
        }

        async fn next_text(ws: &mut Ws) -> Option<String> {
            match rocket::tokio::time::timeout(Duration::from_millis(300), ws.next()).await {
                Ok(Some(Ok(Message::Text(t)))) => Some(t),
                _ => None,
            }
        }

        async fn wait_players(relay: &Relay, room: &str, n: usize) {
            for _ in 0..100 {
                if relay.players(room) == n { return; }
                rocket::tokio::time::sleep(Duration::from_millis(10)).await;
            }
            panic!("expected {} players in {}, got {}", n, room, relay.players(room));
        }

        #[rocket::async_test]
        async fn two_clients_see_each_other_and_rooms_are_isolated() {
            let (port, relay) = start().await;
            let mut a = connect(port, "soundshouter").await;
            let mut b = connect(port, "soundshouter").await;
            let mut c = connect(port, "anderer%20raum").await;
            wait_players(&relay, "soundshouter", 2).await;
            wait_players(&relay, "anderer raum", 1).await;

            let msg = r#"{"t":"p","id":"aaa","d":{"rx":150,"y":100}}"#;
            a.send(Message::Text(msg.into())).await.unwrap();
            assert_eq!(next_text(&mut b).await.as_deref(), Some(msg));
            assert_eq!(next_text(&mut c).await, None);

            let reply = r#"{"t":"p","id":"bbb","d":{"rx":90,"y":80}}"#;
            b.send(Message::Text(reply.into())).await.unwrap();
            assert_eq!(next_text(&mut a).await.as_deref(), Some(reply));

            // too large: dropped, the connection stays usable
            let big = format!(r#"{{"t":"p","id":"aaa","d":"{}"}}"#, "x".repeat(2000));
            a.send(Message::Text(big)).await.unwrap();
            assert_eq!(next_text(&mut b).await, None);
            a.send(Message::Text(msg.into())).await.unwrap();
            assert_eq!(next_text(&mut b).await.as_deref(), Some(msg));

            // leaving: the others get a bye and the slot is free again
            a.close(None).await.unwrap();
            assert_eq!(next_text(&mut b).await.as_deref(), Some(r#"{"id":"aaa","t":"bye"}"#));
            wait_players(&relay, "soundshouter", 1).await;
        }

        #[rocket::async_test]
        async fn full_room_is_refused() {
            let (port, relay) = start().await;
            let mut clients = Vec::new();
            for _ in 0..MAX_PLAYERS {
                clients.push(connect(port, "voll").await);
            }
            wait_players(&relay, "voll", MAX_PLAYERS).await;
            let url = format!("ws://127.0.0.1:{}/api/v1/treff/ws?room=voll", port);
            assert!(tokio_tungstenite::connect_async(url).await.is_err());
            assert!(tokio_tungstenite::connect_async(
                format!("ws://127.0.0.1:{}/api/v1/treff/ws?room=frei", port)).await.is_ok());
        }
    }
}
