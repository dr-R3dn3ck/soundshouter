//! Apple Music provider (experimental): playback through Cider, an unofficial Apple
//! Music client for the desktop, via its local REST API (default port 10767).
//!
//! Not approved by Apple, may break whenever Apple changes its web player; Cider only
//! runs on x86_64 with a graphical session (not on a Raspberry Pi). Requests carry the
//! app token from Cider (Settings > Connectivity > Manage External Application Access)
//! in the `apptoken` header. Endpoints used (as documented by the `cider-api` crate):
//! `GET /api/v1/playback/active`, `now-playing`, `is-playing`, `volume`;
//! `POST play-item {"type": "songs", "id": ...}`, `play`, `pause`, `next`, `volume
//! {"volume": 0.0–1.0}`; the search goes through Cider's Apple Music API passthrough
//! `POST /api/v1/amapi/run-v3 {"path": "/v1/catalog/<storefront>/search?..."}`, so
//! no Apple developer account is needed.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};

use super::secrets::{self, Secrets};
use super::{MusicProvider, Playback, ProviderError, ProviderStatus, SearchPage, Track};

const PAGE: u32 = 10;
const PREFIX: &str = "apple:songs:";

pub struct Cider {
    base: String,
    storefront: String,
    secrets: Arc<Secrets>,
    http: reqwest::Client,
}

fn unavailable(e: reqwest::Error) -> ProviderError {
    ProviderError::Unavailable(format!("Cider: {}", e))
}

fn enc(s: &str) -> String {
    s.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        _ => format!("%{:02X}", b),
    }).collect()
}

/// `{w}x{h}` placeholders of Apple artwork URLs.
fn artwork(v: &Value) -> Option<String> {
    v["url"].as_str().map(|u| u.replace("{w}", "300").replace("{h}", "300").replace("{f}", "jpg"))
}

/// A song resource of the Apple Music API (`{id, attributes: {...}}`).
pub fn parse_song(v: &Value) -> Option<Track> {
    let id = v["id"].as_str()?;
    let a = &v["attributes"];
    Some(Track {
        uri: format!("{}{}", PREFIX, id),
        title: a["name"].as_str().unwrap_or("?").to_string(),
        artist: a["artistName"].as_str().unwrap_or("").to_string(),
        album: a["albumName"].as_str().unwrap_or("").to_string(),
        image_url: artwork(&a["artwork"]),
        duration_ms: a["durationInMillis"].as_u64().unwrap_or(0) as u32,
        link: a["url"].as_str().map(str::to_string),
    })
}

fn parse_apple_artist(v: &Value) -> Option<super::Artist> {
    let id = v["id"].as_str()?;
    Some(super::Artist { uri: format!("apple:artists:{}", id), name: v["attributes"]["name"].as_str().unwrap_or("?").into(),
                         image_url: artwork(&v["attributes"]["artwork"]) })
}

fn parse_apple_album(v: &Value) -> Option<super::Album> {
    let id = v["id"].as_str()?;
    let a = &v["attributes"];
    Some(super::Album { uri: format!("apple:albums:{}", id), name: a["name"].as_str().unwrap_or("?").into(),
                        artist: a["artistName"].as_str().unwrap_or("").into(), image_url: artwork(&a["artwork"]),
                        year: a["releaseDate"].as_str().and_then(|d| d.get(0..4)).map(str::to_string) })
}

/// A playlist resource of the Apple Music API.
fn parse_apple_playlist(v: &Value) -> Option<super::Playlist> {
    let id = v["id"].as_str()?;
    let a = &v["attributes"];
    Some(super::Playlist {
        uri: format!("apple:playlists:{}", id),
        name: a["name"].as_str().unwrap_or("?").to_string(),
        owner: a["curatorName"].as_str().map(str::to_string),
        tracks: None,
        image_url: artwork(&a["artwork"]),
        link: a["url"].as_str().map(str::to_string),
    })
}

/// The passthrough answers with the Apple Music JSON; some versions wrap it in `data`.
fn unwrap_amapi(v: Value) -> Value {
    if v.get("results").is_some() || v["data"].is_array() { v } else if v["data"].is_object() { v["data"].clone() } else { v }
}

impl Cider {
    pub fn new(base: &str, storefront: &str, secrets: Arc<Secrets>) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(1)).timeout(Duration::from_secs(4))
            .build().expect("http client");
        Cider { base: base.trim_end_matches('/').into(), storefront: storefront.trim().to_lowercase(), secrets, http }
    }

    async fn token(&self) -> Option<String> {
        let s = self.secrets.clone();
        rocket::tokio::task::spawn_blocking(move || s.get(secrets::CIDER_APP_TOKEN)).await.ok().flatten()
    }

    async fn request(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> Result<reqwest::Response, ProviderError> {
        let mut req = self.http.request(method, format!("{}{}", self.base, path));
        if let Some(t) = self.token().await { req = req.header("apptoken", t); }
        if let Some(b) = body { req = req.json(&b); }
        let res = req.send().await.map_err(unavailable)?;
        match res.status().as_u16() {
            401 | 403 => Err(ProviderError::NotConfigured("Cider lehnt das App-Token ab (Admin > Party).".into())),
            _ => Ok(res),
        }
    }

    async fn get_json(&self, path: &str) -> Result<Option<Value>, ProviderError> {
        let res = self.request(reqwest::Method::GET, &format!("/api/v1/playback{}", path), None).await?;
        if matches!(res.status().as_u16(), 204 | 404) { return Ok(None); }
        if !res.status().is_success() { return Err(ProviderError::Failed(format!("Cider {}: HTTP {}", path, res.status()))); }
        Ok(res.json().await.ok())
    }

    async fn post(&self, path: &str, body: Option<Value>) -> Result<(), ProviderError> {
        let res = self.request(reqwest::Method::POST, &format!("/api/v1/playback{}", path), body).await?;
        if res.status().is_success() { Ok(()) } else { Err(ProviderError::Failed(format!("Cider {}: HTTP {}", path, res.status()))) }
    }

    async fn amapi(&self, path: &str) -> Result<Value, ProviderError> {
        let res = self.request(reqwest::Method::POST, "/api/v1/amapi/run-v3", Some(json!({ "path": path }))).await?;
        if res.status().as_u16() == 404 { return Err(ProviderError::NotFound); }
        if !res.status().is_success() { return Err(ProviderError::Failed(format!("Cider Apple Music API: HTTP {}", res.status()))); }
        Ok(unwrap_amapi(res.json().await.map_err(unavailable)?))
    }

    fn song_id(uri: &str) -> Result<&str, ProviderError> {
        uri.strip_prefix(PREFIX).filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))
            .ok_or(ProviderError::NotFound)
    }
}

#[rocket::async_trait]
impl MusicProvider for Cider {
    fn id(&self) -> &'static str { "cider" }
    fn label(&self) -> &'static str { "Apple Music (Cider, experimentell)" }
    fn accepts(&self, uri: &str) -> bool { Self::song_id(uri).is_ok() }

    async fn status(&self) -> ProviderStatus {
        let has_token = self.token().await.is_some();
        match self.request(reqwest::Method::GET, "/api/v1/playback/active", None).await {
            Ok(r) if r.status().is_success() => ProviderStatus { connected: true, ready: true, search: true,
                message: (!has_token).then(|| "Cider antwortet ohne App-Token. Für mehr Sicherheit in Cider ein Token anlegen und hier eintragen.".into()) },
            Ok(r) => ProviderStatus { connected: true, message: Some(format!("Cider antwortet mit HTTP {}.", r.status())), ..Default::default() },
            Err(ProviderError::NotConfigured(m)) => ProviderStatus { connected: true, message: Some(m), ..Default::default() },
            Err(_) => ProviderStatus { message: Some(format!("Cider ist unter {} nicht erreichbar. Läuft Cider mit aktivierter API?", self.base)), ..Default::default() },
        }
    }

    async fn search(&self, query: &str, offset: u32) -> Result<SearchPage, ProviderError> {
        let types = if offset == 0 { "songs,albums,artists" } else { "songs" };
        let v = self.amapi(&format!("/v1/catalog/{}/search?term={}&types={}&limit={}&offset={}",
                                    enc(&self.storefront), enc(query), types, PAGE, offset)).await?;
        let songs = &v["results"]["songs"];
        let items: Vec<Track> = songs["data"].as_array().map(|a| a.iter().filter_map(parse_song).collect()).unwrap_or_default();
        let next = songs["next"].is_string().then_some(offset + PAGE);
        let artists = v["results"]["artists"]["data"].as_array().map(|a| a.iter().filter_map(parse_apple_artist).collect()).unwrap_or_default();
        let albums = v["results"]["albums"]["data"].as_array().map(|a| a.iter().filter_map(parse_apple_album).collect()).unwrap_or_default();
        Ok(SearchPage { items, offset, next, artists, albums })
    }

    async fn track(&self, uri: &str) -> Result<Track, ProviderError> {
        let id = Self::song_id(uri)?;
        let v = self.amapi(&format!("/v1/catalog/{}/songs/{}", enc(&self.storefront), id)).await?;
        v["data"].as_array().and_then(|a| a.first()).and_then(parse_song).ok_or(ProviderError::NotFound)
    }

    async fn album(&self, uri: &str) -> Result<super::AlbumPage, ProviderError> {
        let id = uri.strip_prefix("apple:albums:").filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))
            .ok_or(ProviderError::NotFound)?;
        let v = self.amapi(&format!("/v1/catalog/{}/albums/{}", enc(&self.storefront), id)).await?;
        let a = v["data"].as_array().and_then(|d| d.first()).ok_or(ProviderError::NotFound)?;
        let album = parse_apple_album(a).ok_or(ProviderError::NotFound)?;
        let tracks = a["relationships"]["tracks"]["data"].as_array().map(|t| t.iter().filter_map(parse_song).collect()).unwrap_or_default();
        Ok(super::AlbumPage { album, tracks })
    }

    async fn artist(&self, uri: &str) -> Result<super::ArtistPage, ProviderError> {
        let id = uri.strip_prefix("apple:artists:").filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()))
            .ok_or(ProviderError::NotFound)?;
        let v = self.amapi(&format!("/v1/catalog/{}/artists/{}?include=albums", enc(&self.storefront), id)).await?;
        let a = v["data"].as_array().and_then(|d| d.first()).ok_or(ProviderError::NotFound)?;
        let artist = parse_apple_artist(a).ok_or(ProviderError::NotFound)?;
        let albums = a["relationships"]["albums"]["data"].as_array().map(|t| t.iter().filter_map(parse_apple_album).take(10).collect()).unwrap_or_default();
        let songs = self.amapi(&format!("/v1/catalog/{}/search?term={}&types=songs&limit={}", enc(&self.storefront), enc(&artist.name), PAGE)).await;
        let tracks = songs.ok().and_then(|s| s["results"]["songs"]["data"].as_array().map(|d| d.iter().filter_map(parse_song)
            .filter(|t| t.artist.contains(&artist.name)).collect())).unwrap_or_default();
        Ok(super::ArtistPage { artist, albums, tracks })
    }

    async fn playback(&self) -> Result<Option<Playback>, ProviderError> {
        let Some(np) = self.get_json("/now-playing").await? else { return Ok(None) };
        let info = &np["info"];
        let Some(id) = info["playParams"]["id"].as_str() else { return Ok(None) };
        let playing = self.get_json("/is-playing").await?.and_then(|v| v["is_playing"].as_bool()).unwrap_or(false);
        let volume = self.get_json("/volume").await.ok().flatten().and_then(|v| v["volume"].as_f64())
            .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8);
        let track = Track {
            uri: format!("{}{}", PREFIX, id),
            title: info["name"].as_str().unwrap_or("?").to_string(),
            artist: info["artistName"].as_str().unwrap_or("").to_string(),
            album: info["albumName"].as_str().unwrap_or("").to_string(),
            image_url: artwork(&info["artwork"]),
            duration_ms: info["durationInMillis"].as_u64().unwrap_or(0) as u32,
            link: info["url"].as_str().map(str::to_string),
        };
        let position_ms = (info["currentPlaybackTime"].as_f64().unwrap_or(0.0).max(0.0) * 1000.0) as u32;
        Ok(Some(Playback { track, position_ms, playing, volume }))
    }

    async fn play(&self, uri: &str) -> Result<(), ProviderError> {
        // the fallback may be a playlist: apple:playlists:<id>
        if let Some(id) = uri.strip_prefix("apple:playlists:") {
            return self.post("/play-item", Some(json!({ "type": "playlists", "id": id }))).await;
        }
        let id = Self::song_id(uri)?;
        self.post("/play-item", Some(json!({ "type": "songs", "id": id }))).await
    }
    async fn pause(&self) -> Result<(), ProviderError> { self.post("/pause", None).await }
    async fn resume(&self) -> Result<(), ProviderError> { self.post("/play", None).await }
    async fn skip(&self) -> Result<(), ProviderError> { self.post("/next", None).await }
    async fn playlists(&self, query: Option<&str>) -> Result<Vec<super::Playlist>, ProviderError> {
        let v = match query.map(str::trim).filter(|q| !q.is_empty()) {
            Some(q) => self.amapi(&format!("/v1/catalog/{}/search?term={}&types=playlists&limit=10", enc(&self.storefront), enc(q))).await?["results"]["playlists"].clone(),
            None => self.amapi("/v1/me/library/playlists?limit=50").await?,
        };
        Ok(v["data"].as_array().map(|a| a.iter().filter_map(parse_apple_playlist).collect()).unwrap_or_default())
    }

    async fn playlist(&self, input: &str) -> Result<super::Playlist, ProviderError> {
        let s = input.trim();
        // apple:playlists:<id> or https://music.apple.com/de/playlist/<name>/<id>
        let id = s.strip_prefix("apple:playlists:")
            .or_else(|| if s.contains("music.apple.com") { s.split('?').next().unwrap_or("").rsplit('/').next() } else { None })
            .filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
            .ok_or(ProviderError::NotFound)?;
        let uri = format!("apple:playlists:{}", id);
        Ok(super::Playlist { uri: uri.clone(), name: uri, link: s.starts_with("http").then(|| s.to_string()), ..Default::default() })
    }

    async fn set_volume(&self, percent: u8) -> Result<(), ProviderError> {
        self.post("/volume", Some(json!({ "volume": percent.min(100) as f64 / 100.0 }))).await
    }
}

#[cfg(test)]
mod tests {
    //! Against a mock of Cider's API (a Rocket server on a free port).
    use super::*;
    use crate::test_util::TestDb;
    use rocket::serde::json::Json;
    use rocket::{get, post, routes, State};
    use std::sync::Mutex;

    #[derive(Default)]
    struct Mock {
        calls: Mutex<Vec<String>>,
        playing: Mutex<Option<String>>,
    }

    struct Token;
    #[rocket::async_trait]
    impl<'r> rocket::request::FromRequest<'r> for Token {
        type Error = ();
        async fn from_request(req: &'r rocket::Request<'_>) -> rocket::request::Outcome<Self, ()> {
            match req.headers().get_one("apptoken") {
                Some("tok") => rocket::request::Outcome::Success(Token),
                _ => rocket::request::Outcome::Error((rocket::http::Status::Unauthorized, ())),
            }
        }
    }

    #[get("/api/v1/playback/active")]
    fn active(_t: Token) -> rocket::http::Status { rocket::http::Status::NoContent }

    #[get("/api/v1/playback/now-playing")]
    fn now_playing(_t: Token, m: &State<Arc<Mock>>) -> Result<Json<Value>, rocket::http::Status> {
        let id = m.playing.lock().unwrap().clone().ok_or(rocket::http::Status::NoContent)?;
        Ok(Json(json!({"status": "ok", "info": {"name": "Lied", "artistName": "Sängerin", "albumName": "Platte",
            "artwork": {"width": 1000, "height": 1000, "url": "https://img/{w}x{h}bb.jpg"}, "durationInMillis": 210000,
            "playParams": {"id": id, "kind": "song"}, "url": "https://music.apple.com/de/song/1", "currentPlaybackTime": 12.5}})))
    }

    #[get("/api/v1/playback/is-playing")]
    fn is_playing(_t: Token) -> Json<Value> { Json(json!({"status": "ok", "is_playing": true})) }

    #[get("/api/v1/playback/volume")]
    fn volume(_t: Token) -> Json<Value> { Json(json!({"status": "ok", "volume": 0.65})) }

    #[post("/api/v1/playback/<what>", data = "<body>")]
    fn control(_t: Token, what: &str, body: Option<Json<Value>>, m: &State<Arc<Mock>>) -> rocket::http::Status {
        let b = body.map(|b| b.0.to_string()).unwrap_or_default();
        m.calls.lock().unwrap().push(format!("{} {}", what, b).trim().to_string());
        if what == "play-item" {
            *m.playing.lock().unwrap() = Some(serde_json::from_str::<Value>(&b).unwrap()["id"].as_str().unwrap().to_string());
        }
        rocket::http::Status::Ok
    }

    fn song(id: &str) -> Value {
        json!({"id": id, "type": "songs", "attributes": {"name": format!("Song {}", id), "artistName": "Band", "albumName": "Album",
            "durationInMillis": 180000, "artwork": {"url": "https://img/{w}x{h}.jpg"}, "url": format!("https://music.apple.com/de/song/{}", id)}})
    }

    #[post("/api/v1/amapi/run-v3", data = "<body>")]
    fn amapi(_t: Token, body: Json<Value>, m: &State<Arc<Mock>>) -> Result<Json<Value>, rocket::http::Status> {
        let path = body["path"].as_str().unwrap().to_string();
        m.calls.lock().unwrap().push(format!("amapi {}", path));
        if path.starts_with("/v1/catalog/de/search?term=ab%20ba&types=songs,albums,artists&limit=10&offset=0") {
            Ok(Json(json!({"results": {"songs": {"data": [song("11"), song("12")], "next": "/v1/catalog/de/search?offset=10"},
                "artists": {"data": [{"id": "77", "attributes": {"name": "Band"}}]},
                "albums": {"data": [{"id": "55", "attributes": {"name": "Album", "artistName": "Band", "releaseDate": "1979-01-01"}}]}}})))
        } else if path == "/v1/catalog/de/albums/55" {
            Ok(Json(json!({"data": [{"id": "55", "attributes": {"name": "Album", "artistName": "Band"},
                "relationships": {"tracks": {"data": [song("11")]}}}]})))
        } else if path == "/v1/catalog/de/songs/11" {
            Ok(Json(json!({"data": {"data": [song("11")]}})))
        } else {
            Err(rocket::http::Status::NotFound)
        }
    }

    async fn mock() -> (String, Arc<Mock>) {
        let m = Arc::new(Mock::default());
        let port = crate::test_util::free_port();
        let figment = rocket::Config::figment().merge(("port", port)).merge(("address", "127.0.0.1")).merge(("log_level", "off"));
        let rocket = rocket::custom(figment).manage(m.clone())
            .mount("/", routes![active, now_playing, is_playing, volume, control, amapi]);
        rocket::tokio::spawn(async move { let _ = rocket.launch().await; });
        for _ in 0..50 {
            if rocket::tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() { break; }
            rocket::tokio::time::sleep(Duration::from_millis(50)).await;
        }
        (format!("http://127.0.0.1:{}", port), m)
    }

    #[rocket::async_test]
    async fn token_search_play_and_control() {
        let db = TestDb::new();
        let (base, m) = mock().await;
        let secrets = Arc::new(Secrets::new([5; 32], &db.uri));
        let c = Cider::new(&base, "DE", secrets.clone());

        let st = c.status().await;
        assert!(st.connected && !st.ready && st.message.unwrap().contains("App-Token"), "no token yet");
        assert!(matches!(c.search("x", 0).await, Err(ProviderError::NotConfigured(_))));
        secrets.set(secrets::CIDER_APP_TOKEN, "tok").unwrap();
        assert!(c.status().await.ready);

        let page = c.search("ab ba", 0).await.unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.next, Some(10));
        let t = &page.items[0];
        assert_eq!((t.uri.as_str(), t.artist.as_str(), t.duration_ms), ("apple:songs:11", "Band", 180000));
        assert_eq!(t.image_url.as_deref(), Some("https://img/300x300.jpg"));
        assert_eq!(c.track("apple:songs:11").await.unwrap().title, "Song 11", "wrapped in data");
        assert_eq!((page.artists[0].uri.as_str(), page.albums[0].year.as_deref()), ("apple:artists:77", Some("1979")));
        let album = c.album("apple:albums:55").await.unwrap();
        assert_eq!((album.album.name.as_str(), album.tracks.len()), ("Album", 1));
        assert_eq!(c.track("apple:songs:99").await, Err(ProviderError::NotFound));
        assert_eq!(c.track("apple:songs:../x").await, Err(ProviderError::NotFound));

        assert_eq!(c.playback().await.unwrap(), None);
        c.play("apple:songs:11").await.unwrap();
        let p = c.playback().await.unwrap().unwrap();
        assert_eq!((p.track.uri.as_str(), p.position_ms, p.playing, p.volume), ("apple:songs:11", 12500, true, Some(65)));
        c.set_volume(40).await.unwrap();
        c.pause().await.unwrap();
        c.resume().await.unwrap();
        c.skip().await.unwrap();
        c.play("apple:playlists:pl.1").await.unwrap();
        let calls: Vec<String> = m.calls.lock().unwrap().iter().filter(|c| !c.starts_with("amapi")).cloned().collect();
        assert_eq!(calls, [r#"play-item {"id":"11","type":"songs"}"#, r#"volume {"volume":0.4}"#, "pause", "play", "next",
                           r#"play-item {"id":"pl.1","type":"playlists"}"#]);
    }

    #[rocket::async_test]
    async fn unreachable_cider_is_reported() {
        let db = TestDb::new();
        let c = Cider::new(&format!("http://127.0.0.1:{}", crate::test_util::free_port()), "de", Arc::new(Secrets::new([5; 32], &db.uri)));
        assert!(!c.status().await.connected);
        assert!(matches!(c.playback().await, Err(ProviderError::Unavailable(_))));
        assert!(c.accepts("apple:songs:123") && !c.accepts("spotify:track:1"));
    }
}
