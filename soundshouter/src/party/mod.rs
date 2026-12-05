//! Party mode: a shared music queue for the guests.
//!
//! Guests search a music service, request songs under their nickname and vote for the
//! songs of others. Soundshouter keeps the queue itself (SQLite, [`store`]) and only
//! uses the music service as a player ([`MusicProvider`]): the [`engine`] starts the
//! song with the most votes when the previous one has ended, lowers the music while a
//! sound plays ("ducking") and pauses it when an admin pauses playback.
//!
//! Providers:
//! - [`soloist`]: Spotify, played by the official headless player "Spotify Soloist"
//!   (local WebSocket API); search and playlist export through the Spotify Web API
//!   ([`spotify_web`]). Needs Spotify Premium of the host.
//! - [`cider`]: Apple Music through the local API of the Cider client (experimental,
//!   unofficial, x86_64 desktop only).
//! - [`demo`]: a made-up catalog without a music service, to try the party mode out.

pub mod api;
pub mod cider;
pub mod demo;
pub mod engine;
pub mod secrets;
pub mod soloist;
pub mod soloist_proc;
pub mod spotify_web;
pub mod store;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rocket::serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::config::Config;
use secrets::Secrets;

/// A song of the music service.
#[derive(Serialize, Deserialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct Track {
    /// provider specific id, e.g. `spotify:track:...`, `apple:songs:...`, `demo:track:...`
    pub uri: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub image_url: Option<String>,
    pub duration_ms: u32,
    /// page of the song at the music service
    pub link: Option<String>,
}

/// One page of search results.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct SearchPage {
    pub items: Vec<Track>,
    pub offset: u32,
    /// offset of the next page, if there may be more
    pub next: Option<u32>,
    /// matching artists and albums (first page only)
    pub artists: Vec<Artist>,
    pub albums: Vec<Album>,
}

#[derive(Serialize, Deserialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct Artist {
    /// e.g. `spotify:artist:...`, `apple:artists:...`, `demo:artist:...`
    pub uri: String,
    pub name: String,
    pub image_url: Option<String>,
}

#[derive(Serialize, Deserialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct Album {
    /// e.g. `spotify:album:...`, `apple:albums:...`, `demo:album:...`
    pub uri: String,
    pub name: String,
    pub artist: String,
    pub image_url: Option<String>,
    /// release year
    pub year: Option<String>,
}

/// An album with its songs.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct AlbumPage {
    pub album: Album,
    pub tracks: Vec<Track>,
}

/// An artist with albums and songs.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct ArtistPage {
    pub artist: Artist,
    pub albums: Vec<Album>,
    pub tracks: Vec<Track>,
}

/// A playlist of the music service (fallback music when nobody requested anything).
#[derive(Serialize, Deserialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct Playlist {
    /// e.g. `spotify:playlist:...`, `apple:playlists:...`
    pub uri: String,
    pub name: String,
    pub owner: Option<String>,
    pub tracks: Option<u32>,
    pub image_url: Option<String>,
    pub link: Option<String>,
}

/// What the music service is playing right now.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playback {
    pub track: Track,
    pub position_ms: u32,
    pub playing: bool,
    /// 0–100, if known
    pub volume: Option<u8>,
}

/// State of the connection to the music service.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct ProviderStatus {
    /// the player is reachable
    pub connected: bool,
    /// the player can play (logged in, device ready)
    pub ready: bool,
    /// search works (credentials set)
    pub search: bool,
    /// German text for the admin if something is missing
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ProviderError {
    /// the player or service is not reachable
    Unavailable(String),
    /// credentials missing or rejected
    NotConfigured(String),
    /// the song is not known to the service
    NotFound,
    /// the service refused the request
    Failed(String),
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::Unavailable(m) | ProviderError::NotConfigured(m) | ProviderError::Failed(m) => f.write_str(m),
            ProviderError::NotFound => f.write_str("nicht gefunden"),
        }
    }
}

/// A music service that plays the party queue.
#[rocket::async_trait]
pub trait MusicProvider: Send + Sync {
    /// "spotify", "cider" or "demo"
    fn id(&self) -> &'static str;
    /// name shown in the web app
    fn label(&self) -> &'static str;
    /// true if `uri` is a song of this provider
    fn accepts(&self, uri: &str) -> bool;
    /// starts background work (connections); called once the server runs
    fn start(&self) {}
    async fn status(&self) -> ProviderStatus;
    async fn search(&self, query: &str, offset: u32) -> Result<SearchPage, ProviderError>;
    async fn track(&self, uri: &str) -> Result<Track, ProviderError>;
    /// an album and its songs
    async fn album(&self, _uri: &str) -> Result<AlbumPage, ProviderError> { Err(ProviderError::NotFound) }
    /// an artist with albums and songs
    async fn artist(&self, _uri: &str) -> Result<ArtistPage, ProviderError> { Err(ProviderError::NotFound) }
    /// None if nothing is loaded
    async fn playback(&self) -> Result<Option<Playback>, ProviderError>;
    /// starts a song (or a playlist, for the fallback) right away
    async fn play(&self, uri: &str) -> Result<(), ProviderError>;
    async fn pause(&self) -> Result<(), ProviderError>;
    async fn resume(&self) -> Result<(), ProviderError>;
    /// skips a song that is not from the party queue (fallback playlist, autoplay)
    async fn skip(&self) -> Result<(), ProviderError>;
    async fn set_volume(&self, percent: u8) -> Result<(), ProviderError>;
    /// playlists: matching `query`, or the host's own (None); empty if not supported
    async fn playlists(&self, _query: Option<&str>) -> Result<Vec<Playlist>, ProviderError> { Ok(vec![]) }
    /// a playlist from a URI or a link the admin pasted, with its name if it can be looked up
    async fn playlist(&self, _input: &str) -> Result<Playlist, ProviderError> { Err(ProviderError::NotFound) }
    /// the playlist the music is played from, with its name, if the player knows it
    fn playing_context(&self) -> Option<Playlist> { None }
    /// the player process soundshouter runs, if any
    fn player_process(&self) -> Option<soloist_proc::PlayerProcess> { None }
    /// restarts that process; false if there is none
    fn restart_player(&self) -> bool { false }
}

/// Max. cached search pages / songs.
const CACHE_ENTRIES: usize = 500;
const CACHE_TTL: Duration = Duration::from_secs(600);

/// Shared party state (managed by Rocket, also used by the engine).
pub struct Party {
    pub conf: crate::config::Party,
    pub provider: Arc<dyn MusicProvider>,
    pub secrets: Arc<Secrets>,
    /// Spotify Web API (search, playlist export), only with the Spotify provider
    pub spotify: Option<Arc<spotify_web::SpotifyWeb>>,
    /// what is playing, written by the engine
    pub now: Mutex<engine::NowState>,
    /// wakes the engine up (new request, admin action)
    pub wake: rocket::tokio::sync::Notify,
    pub commands: Mutex<Vec<engine::Command>>,
    /// songs seen in search results, so a request needs no extra lookup
    tracks: Mutex<HashMap<String, (Track, Instant)>>,
    searches: Mutex<HashMap<(String, u32), (SearchPage, Instant)>>,
    /// running Spotify login: (state, code verifier, started)
    pub oauth: Mutex<Option<(String, String, Instant)>>,
    /// start the engine with the server (off in API tests that check the queue itself)
    pub run_engine: bool,
    /// an admin stopped the music (Admin > Party); requests still queue up
    pub stopped: std::sync::atomic::AtomicBool,
    /// music volume in percent (before the main volume); -1 until known
    music: std::sync::atomic::AtomicI16,
    /// music level while a sound plays, percent
    duck: std::sync::atomic::AtomicU8,
    /// fallback playlist chosen by an admin (or from the config)
    fallback: Mutex<Option<Playlist>>,
    /// playlists the admins have added for the fallback music (one of them is active)
    saved_playlists: Mutex<Vec<Playlist>>,
    /// playlists seen in the admin's searches (names, covers)
    known_playlists: Mutex<HashMap<String, Playlist>>,
    /// downvotes that vote a song out (0 = off)
    downvote_threshold: std::sync::atomic::AtomicU32,
    /// without requests and fallback the service may play on by itself (Spotify autoplay)
    autoplay: std::sync::atomic::AtomicBool,
    /// where admin settings (fallback playlist) are kept; none in tests
    settings_path: std::sync::OnceLock<std::path::PathBuf>,
}

/// Admin settings of the party kept over restarts (`party.json` next to the database).
#[derive(Serialize, Deserialize, Debug, Default)]
struct Settings {
    fallback: Option<Playlist>,
    #[serde(default)]
    saved_playlists: Vec<Playlist>,
    #[serde(default)]
    downvote_threshold: Option<u32>,
    #[serde(default)]
    autoplay: Option<bool>,
}

impl Party {
    pub fn new(conf: crate::config::Party, provider: Arc<dyn MusicProvider>, secrets: Arc<Secrets>,
               spotify: Option<Arc<spotify_web::SpotifyWeb>>) -> Self {
        Party {
            provider, secrets, spotify,
            now: Mutex::new(engine::NowState::default()),
            wake: rocket::tokio::sync::Notify::new(),
            commands: Mutex::new(Vec::new()),
            tracks: Mutex::new(HashMap::new()),
            searches: Mutex::new(HashMap::new()),
            oauth: Mutex::new(None),
            run_engine: true,
            stopped: std::sync::atomic::AtomicBool::new(false),
            music: std::sync::atomic::AtomicI16::new(-1),
            duck: std::sync::atomic::AtomicU8::new(conf.duck_percent.min(100)),
            known_playlists: Mutex::new(HashMap::new()),
            saved_playlists: Mutex::new(Vec::new()),
            fallback: Mutex::new(conf.fallback_playlist.as_deref().map(str::trim).filter(|f| !f.is_empty())
                .map(|uri| Playlist { uri: uri.to_string(), name: uri.to_string(), ..Default::default() })),
            settings_path: std::sync::OnceLock::new(),
            downvote_threshold: std::sync::atomic::AtomicU32::new(conf.downvote_threshold),
            autoplay: std::sync::atomic::AtomicBool::new(conf.autoplay),
            conf,
        }
    }

    /// Builds the party state from the config; None if party mode is off.
    pub fn from_config(conf: &Config) -> Option<Arc<Party>> {
        let pc = conf.party()?;
        let key_path = pc.key_file.clone().unwrap_or_else(|| secrets::default_key_path(&conf.general.db_uri));
        let secrets = match Secrets::from_key_file(&key_path, &conf.general.db_uri) {
            Ok(s) => Arc::new(s),
            Err(e) => {
                log::error!("party mode disabled: key file {}: {}", key_path.display(), e);
                return None;
            }
        };
        let (provider, spotify): (Arc<dyn MusicProvider>, _) = match pc.provider.as_str() {
            "spotify" => {
                let web = Arc::new(spotify_web::SpotifyWeb::new(secrets.clone()));
                let process = pc.soloist_start.then(|| soloist_proc::SoloistProcess::new(soloist_proc::ProcConfig {
                    bin: pc.soloist_bin.clone(),
                    device_name: pc.soloist_device.clone(),
                    ws_addr: soloist_proc::ws_addr(&pc.soloist_ws),
                    data_dir: pc.soloist_data_dir.clone(),
                }, secrets.clone()));
                (Arc::new(soloist::Soloist::new(&pc.soloist_ws, web.clone()).with_process(process)), Some(web))
            }
            "cider" => (Arc::new(cider::Cider::new(&pc.cider_url, &pc.cider_storefront, secrets.clone())), None),
            "demo" => (Arc::new(demo::Demo::default()), None),
            other => {
                log::error!("party mode disabled: unknown provider {:?} (spotify, cider or demo)", other);
                return None;
            }
        };
        log::info!("party mode on, provider {}", provider.id());
        Some(Arc::new(Party::new(pc, provider, secrets, spotify)))
    }

    /// Loads the admin settings from `path` and keeps them there from now on.
    pub fn use_settings(&self, path: std::path::PathBuf) {
        if let Ok(text) = std::fs::read_to_string(&path) {
            match serde_json::from_str::<Settings>(&text) {
                Ok(s) => {
                    if s.fallback.is_some() { *self.fallback.lock().unwrap() = s.fallback; }
                    *self.saved_playlists.lock().unwrap() = s.saved_playlists;
                    if let Some(t) = s.downvote_threshold { self.downvote_threshold.store(t, std::sync::atomic::Ordering::Relaxed); }
                    if let Some(a) = s.autoplay { self.autoplay.store(a, std::sync::atomic::Ordering::Relaxed); }
                }
                Err(e) => log::warn!("{}: {}", path.display(), e),
            }
        }
        let _ = self.settings_path.set(path);
    }

    pub fn fallback(&self) -> Option<Playlist> { self.fallback.lock().unwrap().clone() }

    fn save_settings(&self) {
        if let Some(path) = self.settings_path.get() {
            let s = Settings { fallback: self.fallback(), saved_playlists: self.saved_playlists(), downvote_threshold: Some(self.downvote_threshold()), autoplay: Some(self.autoplay()) };
            let text = serde_json::to_string_pretty(&s).unwrap_or_default();
            if let Err(e) = std::fs::write(path, text) { log::warn!("{}: {}", path.display(), e); }
        }
    }

    /// The added playlists; the active fallback is always among them.
    pub fn saved_playlists(&self) -> Vec<Playlist> {
        let mut list = self.saved_playlists.lock().unwrap().clone();
        if let Some(f) = self.fallback() { if !list.iter().any(|p| p.uri == f.uri) { list.insert(0, f); } }
        list
    }

    /// Remembers playlists from a search, so choosing one keeps its name and cover.
    pub fn remember_playlists(&self, list: &[Playlist]) {
        let mut m = self.known_playlists.lock().unwrap();
        if m.len() > CACHE_ENTRIES { m.clear(); }
        for p in list { m.insert(p.uri.clone(), p.clone()); }
    }

    pub fn known_playlist(&self, uri: &str) -> Option<Playlist> {
        self.known_playlists.lock().unwrap().get(uri).cloned()
    }

    /// Fills in the name (and cover) of an added playlist that only has its id, e.g.
    /// from the player once it plays (Spotify's own mixes cannot be read via the Web API).
    pub fn learn_playlist(&self, info: &Playlist) {
        let unnamed = |p: &Playlist| p.name == p.uri || p.name.is_empty();
        let mut changed = false;
        {
            let mut list = self.saved_playlists.lock().unwrap();
            for p in list.iter_mut().filter(|p| p.uri == info.uri && unnamed(p)) {
                p.name = info.name.clone();
                if p.image_url.is_none() { p.image_url = info.image_url.clone(); }
                if p.owner.is_none() { p.owner = info.owner.clone(); }
                changed = true;
            }
            let mut fb = self.fallback.lock().unwrap();
            if let Some(f) = fb.as_mut().filter(|f| f.uri == info.uri && unnamed(f)) {
                f.name = info.name.clone();
                if f.image_url.is_none() { f.image_url = info.image_url.clone(); }
                changed = true;
            }
        }
        if changed { self.save_settings(); }
    }

    /// Adds a playlist to the list without playing it.
    pub fn save_playlist(&self, p: Playlist) {
        {
            let mut list = self.saved_playlists.lock().unwrap();
            if !list.iter().any(|x| x.uri == p.uri) { list.push(p); }
        }
        self.save_settings();
    }

    /// Forgets an added playlist; if it was active there is no fallback music any more.
    pub fn remove_saved_playlist(&self, uri: &str) -> bool {
        let removed = {
            let mut list = self.saved_playlists.lock().unwrap();
            let before = list.len();
            list.retain(|p| p.uri != uri);
            before != list.len()
        };
        let was_active = self.fallback().is_some_and(|f| f.uri == uri);
        if was_active { self.set_fallback(None); } else { self.save_settings(); }
        removed || was_active
    }

    /// Sets (or clears) the fallback playlist (and remembers it in the list); the engine
    /// plays it at once if no request plays.
    pub fn set_fallback(&self, p: Option<Playlist>) {
        if let Some(pl) = &p {
            let mut list = self.saved_playlists.lock().unwrap();
            match list.iter_mut().find(|x| x.uri == pl.uri) {
                Some(x) => *x = pl.clone(),
                None => list.push(pl.clone()),
            }
        }
        *self.fallback.lock().unwrap() = p;
        self.save_settings();
        self.command(engine::Command::Fallback);
    }

    pub fn autoplay(&self) -> bool { self.autoplay.load(std::sync::atomic::Ordering::Relaxed) }

    pub fn set_autoplay(&self, on: bool) {
        self.autoplay.store(on, std::sync::atomic::Ordering::Relaxed);
        self.save_settings();
    }

    pub fn downvote_threshold(&self) -> u32 { self.downvote_threshold.load(std::sync::atomic::Ordering::Relaxed) }

    pub fn set_downvote_threshold(&self, t: u32) {
        self.downvote_threshold.store(t, std::sync::atomic::Ordering::Relaxed);
        self.save_settings();
        self.wake.notify_one();
    }

    /// music volume set by an admin or reported by the player
    pub fn music_volume(&self) -> Option<u8> {
        let v = self.music.load(std::sync::atomic::Ordering::Relaxed);
        (v >= 0).then_some(v as u8)
    }
    pub fn set_music_volume(&self, v: u8) { self.music.store(v.min(100) as i16, std::sync::atomic::Ordering::Relaxed) }
    /// remembers the player's volume as the music level, unless one is set already
    pub fn init_music_volume(&self, v: u8) {
        let _ = self.music.compare_exchange(-1, v.min(100) as i16, std::sync::atomic::Ordering::Relaxed, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn duck_percent(&self) -> u8 { self.duck.load(std::sync::atomic::Ordering::Relaxed) }
    pub fn set_duck_percent(&self, v: u8) { self.duck.store(v.min(100), std::sync::atomic::Ordering::Relaxed) }

    pub fn is_stopped(&self) -> bool { self.stopped.load(std::sync::atomic::Ordering::Acquire) }

    /// Stops or starts the music; returns false if it was so already.
    pub fn set_stopped(&self, stop: bool) -> bool {
        let changed = self.stopped.swap(stop, std::sync::atomic::Ordering::AcqRel) != stop;
        if changed { self.wake.notify_one(); }
        changed
    }

    /// Asks the engine to do something soon.
    pub fn command(&self, c: engine::Command) {
        self.commands.lock().unwrap().push(c);
        self.wake.notify_one();
    }

    pub fn remember_tracks(&self, tracks: &[Track]) {
        let now = Instant::now();
        let mut m = self.tracks.lock().unwrap();
        if m.len() + tracks.len() > CACHE_ENTRIES {
            m.retain(|_, (_, at)| now.duration_since(*at) < CACHE_TTL);
            if m.len() + tracks.len() > CACHE_ENTRIES { m.clear(); }
        }
        for t in tracks { m.insert(t.uri.clone(), (t.clone(), now)); }
    }

    pub fn known_track(&self, uri: &str) -> Option<Track> {
        self.tracks.lock().unwrap().get(uri).filter(|(_, at)| at.elapsed() < CACHE_TTL).map(|(t, _)| t.clone())
    }

    /// Search with a short cache (the Spotify Web API has a rate limit).
    pub async fn search(&self, query: &str, offset: u32) -> Result<SearchPage, ProviderError> {
        let key = (query.to_lowercase(), offset);
        if let Some((page, at)) = self.searches.lock().unwrap().get(&key) {
            if at.elapsed() < CACHE_TTL { return Ok(page.clone()); }
        }
        let page = self.provider.search(query, offset).await?;
        self.remember_tracks(&page.items);
        let mut s = self.searches.lock().unwrap();
        if s.len() >= CACHE_ENTRIES { s.clear(); }
        s.insert(key, (page.clone(), Instant::now()));
        Ok(page)
    }

    pub async fn album(&self, uri: &str) -> Result<AlbumPage, ProviderError> {
        let page = self.provider.album(uri).await?;
        self.remember_tracks(&page.tracks);
        Ok(page)
    }

    pub async fn artist(&self, uri: &str) -> Result<ArtistPage, ProviderError> {
        let page = self.provider.artist(uri).await?;
        self.remember_tracks(&page.tracks);
        Ok(page)
    }

    /// The song for a request: from the search cache or asked from the provider.
    pub async fn lookup(&self, uri: &str) -> Result<Track, ProviderError> {
        if let Some(t) = self.known_track(uri) { return Ok(t); }
        let t = self.provider.track(uri).await?;
        self.remember_tracks(std::slice::from_ref(&t));
        Ok(t)
    }
}

/// Shortens a text from a music service for the database / the web app.
pub fn clip(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(max).collect::<String>().trim().to_string()
}

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}
