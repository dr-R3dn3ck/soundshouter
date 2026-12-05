//! Server status and admin controls: pause/resume playback and shut the server down.
//!
//! [`Control`] is shared between the API and the audio player thread. While paused the
//! player ignores every queue message, so the pause also covers sounds that are sent
//! straight to the MQTT broker (hardware buttons); sounds that are playing stop at once.
//!
//! [`AdminThrottle`] slows down guessing the admin secret: after a few wrong secrets
//! from one address, admin requests from that address are refused for a while.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{info, warn};
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::serde::Serialize;
use rocket::{get, post, put, Shutdown, State};
use utoipa::ToSchema;

use crate::events::Events;
use crate::queue::QueuePublisher;
use crate::uploads::Admin;

const PLAYER_STARTING: u8 = 0;
const PLAYER_OK: u8 = 1;
const PLAYER_NO_DEVICE: u8 = 2;

/// State shared by the API and the audio player.
pub struct Control {
    paused: AtomicBool,
    player: AtomicU8,
    /// sounds that are playing right now
    active: AtomicUsize,
    /// raised to stop everything that is playing
    stop_generation: AtomicU64,
    /// main volume (sounds and music), percent
    master: AtomicU8,
    /// volume of the sounds, percent
    sounds: AtomicU8,
}

impl Default for Control {
    fn default() -> Self {
        Control { paused: AtomicBool::new(false), player: AtomicU8::new(PLAYER_STARTING), active: AtomicUsize::new(0),
                  stop_generation: AtomicU64::new(0), master: AtomicU8::new(100), sounds: AtomicU8::new(100) }
    }
}

impl Control {
    pub fn is_paused(&self) -> bool { self.paused.load(Ordering::Acquire) }

    /// Pauses playback and stops the sounds that are playing. Returns false if it was paused already.
    pub fn pause(&self) -> bool {
        let changed = !self.paused.swap(true, Ordering::AcqRel);
        self.stop_generation.fetch_add(1, Ordering::AcqRel);
        changed
    }

    /// Returns false if playback was not paused.
    pub fn resume(&self) -> bool { self.paused.swap(false, Ordering::AcqRel) }

    pub fn stop_generation(&self) -> u64 { self.stop_generation.load(Ordering::Acquire) }

    pub fn playing(&self) -> usize { self.active.load(Ordering::Acquire) }
    pub fn sound_started(&self) { self.active.fetch_add(1, Ordering::AcqRel); }
    pub fn sound_ended(&self) {
        let mut n = self.active.load(Ordering::Acquire);
        while n > 0 {
            match self.active.compare_exchange_weak(n, n - 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => break,
                Err(now) => n = now,
            }
        }
    }

    pub fn master(&self) -> u8 { self.master.load(Ordering::Relaxed) }
    pub fn sounds(&self) -> u8 { self.sounds.load(Ordering::Relaxed) }
    pub fn set_master(&self, v: u8) { self.master.store(v.min(100), Ordering::Relaxed) }
    pub fn set_sounds(&self, v: u8) { self.sounds.store(v.min(100), Ordering::Relaxed) }
    /// factor for the samples of a sound: main volume × sound volume
    pub fn sound_gain(&self) -> f32 { self.master() as f32 * self.sounds() as f32 / 10_000.0 }

    pub fn player_ready(&self) { self.player.store(PLAYER_OK, Ordering::Release); }
    pub fn player_has_no_device(&self) { self.player.store(PLAYER_NO_DEVICE, Ordering::Release); }

    fn player_state(&self) -> &'static str {
        match self.player.load(Ordering::Acquire) {
            PLAYER_OK => "ok",
            PLAYER_NO_DEVICE => "no_audio_device",
            PLAYER_STARTING => "starting",
            _ => "unknown",
        }
    }
}

// ---------------------------------------------------------------------------
// admin secret: limit wrong attempts

/// Wrong admin secrets per client address.
pub struct AdminThrottle {
    max_failures: u32,
    lock: Duration,
    failures: Mutex<HashMap<IpAddr, (u32, Instant)>>,
}

const MAX_THROTTLE_ENTRIES: usize = 4096;

impl AdminThrottle {
    /// `max_failures` wrong secrets lock the address for `lock`; 0 disables the limit.
    pub fn new(max_failures: u32, lock: Duration) -> Self {
        AdminThrottle { max_failures, lock, failures: Mutex::new(HashMap::new()) }
    }

    /// Seconds the address still has to wait, if it is locked.
    pub fn locked(&self, ip: IpAddr, now: Instant) -> Option<u64> {
        if self.max_failures == 0 { return None; }
        let failures = self.failures.lock().unwrap();
        match failures.get(&ip) {
            Some((n, at)) if *n >= self.max_failures && now.saturating_duration_since(*at) < self.lock =>
                Some((self.lock - now.saturating_duration_since(*at)).as_secs().max(1)),
            _ => None,
        }
    }

    pub fn failed(&self, ip: IpAddr, now: Instant) {
        if self.max_failures == 0 { return; }
        let mut failures = self.failures.lock().unwrap();
        let lock = self.lock;
        if failures.len() >= MAX_THROTTLE_ENTRIES {
            failures.retain(|_, (_, at)| now.saturating_duration_since(*at) < lock);
        }
        let e = failures.entry(ip).or_insert((0, now));
        // old failures are forgotten once the lock time has passed
        if now.saturating_duration_since(e.1) >= lock { e.0 = 0; }
        e.0 += 1;
        e.1 = now;
        if e.0 == self.max_failures {
            warn!("{} wrong admin secrets from {}: locked for {} s", e.0, ip, lock.as_secs());
        }
    }

    pub fn succeeded(&self, ip: IpAddr) {
        self.failures.lock().unwrap().remove(&ip);
    }
}

// ---------------------------------------------------------------------------
// endpoints

/// What the server is doing right now.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct ServerStatus {
    /// always "ok" when the API answers
    pub status: &'static str,
    /// an admin paused playback: nothing is played
    pub paused: bool,
    /// the API is connected to the play queue (MQTT broker)
    pub queue_connected: bool,
    /// ok, starting or no_audio_device
    pub player: &'static str,
    /// sounds playing right now
    pub playing: usize,
}

/// Sent to the browsers (SSE event `control`) when playback is paused or resumed.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct ControlEvent {
    pub paused: bool,
}

pub fn server_status(control: &Control, queue: Option<&QueuePublisher>) -> ServerStatus {
    ServerStatus {
        status: "ok",
        paused: control.is_paused(),
        queue_connected: queue.is_some_and(|q| q.is_connected()),
        player: control.player_state(),
        playing: control.playing(),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/status",
    responses((status = OK, description = "Server status (also served on /api/v1/)", body = ServerStatus))
)]
#[get("/status")]
pub fn status(control: &State<Arc<Control>>, queue: &State<QueuePublisher>) -> Json<ServerStatus> {
    Json(server_status(control, Some(queue)))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/pause",
    responses((status = OK, description = "Playback paused: playing sounds stop, new ones are refused (also from MQTT)", body = ServerStatus),
              (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[post("/admin/pause")]
pub fn pause(_admin: Admin, control: &State<Arc<Control>>, queue: &State<QueuePublisher>, events: &State<Events>) -> Json<ServerStatus> {
    if control.pause() {
        info!("playback paused by an admin");
        events.control(true);
    }
    Json(server_status(control, Some(queue)))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/resume",
    responses((status = OK, description = "Playback resumed", body = ServerStatus), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[post("/admin/resume")]
pub fn resume(_admin: Admin, control: &State<Arc<Control>>, queue: &State<QueuePublisher>, events: &State<Events>) -> Json<ServerStatus> {
    if control.resume() {
        info!("playback resumed by an admin");
        events.control(false);
    }
    Json(server_status(control, Some(queue)))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/shutdown",
    responses((status = 202, description = "The server shuts down"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[post("/admin/shutdown")]
pub fn shutdown(_admin: Admin, shutdown: Shutdown) -> Status {
    warn!("shutdown requested by an admin");
    shutdown.notify();
    Status::Accepted
}

/// The admin's mixer: main volume, sounds, music and how far the music goes down
/// while a sound plays (all in percent). Music values only with party mode.
#[derive(Serialize, rocket::serde::Deserialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct Mixer {
    pub master: Option<u8>,
    pub sounds: Option<u8>,
    pub music: Option<u8>,
    /// music volume in percent of its level while a sound plays (100 = not lowered)
    pub duck: Option<u8>,
}

/// The mixer is kept in `mixer.json` next to the database, so a restart keeps the volumes.
pub fn mixer_path(conf: &crate::config::Config) -> std::path::PathBuf {
    std::path::Path::new(&conf.general.db_uri).parent().map(|p| p.join("mixer.json"))
        .unwrap_or_else(|| std::path::PathBuf::from("mixer.json"))
}

/// Applies a stored mixer (missing or broken file: defaults).
pub fn load_mixer(path: &std::path::Path, control: &Control, party: Option<&crate::party::Party>) {
    let Ok(text) = std::fs::read_to_string(path) else { return };
    let Ok(m) = serde_json::from_str::<Mixer>(&text) else { warn!("{}: not readable, mixer reset", path.display()); return };
    apply_mixer(&m, control, party);
}

fn apply_mixer(m: &Mixer, control: &Control, party: Option<&crate::party::Party>) {
    if let Some(v) = m.master { control.set_master(v); }
    if let Some(v) = m.sounds { control.set_sounds(v); }
    if let Some(p) = party {
        if let Some(v) = m.music { p.set_music_volume(v); }
        if let Some(v) = m.duck { p.set_duck_percent(v); }
    }
}

fn mixer_state(control: &Control, party: &crate::party::api::PartyHandle) -> Mixer {
    let p = party.0.as_ref();
    Mixer { master: Some(control.master()), sounds: Some(control.sounds()),
            music: p.and_then(|p| p.music_volume()), duck: p.map(|p| p.duck_percent()) }
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/mixer",
    responses((status = OK, description = "Volumes in percent (music and duck only in party mode; music null until the player reported it)", body = Mixer),
              (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[get("/admin/mixer")]
pub fn get_mixer(_admin: Admin, control: &State<Arc<Control>>, party: &State<crate::party::api::PartyHandle>) -> Json<Mixer> {
    Json(mixer_state(control, party))
}

#[utoipa::path(
    put,
    path = "/api/v1/admin/mixer",
    request_body = Mixer,
    responses((status = OK, description = "Changed; fields left out stay as they are. Applies to playing sounds at once.", body = Mixer),
              (status = 401, description = "Wrong secret"), (status = 422, description = "Value above 100")),
    security(("admin_secret" = []))
)]
#[put("/admin/mixer", data = "<body>")]
pub fn put_mixer(_admin: Admin, control: &State<Arc<Control>>, party: &State<crate::party::api::PartyHandle>,
                 conf: &State<crate::config::Config>, body: Json<Mixer>) -> Result<Json<Mixer>, Status> {
    let m = body.into_inner();
    if [m.master, m.sounds, m.music, m.duck].iter().flatten().any(|v| *v > 100) { return Err(Status::UnprocessableEntity); }
    apply_mixer(&m, control, party.0.as_deref());
    let state = mixer_state(control, party);
    let path = mixer_path(conf);
    if let Err(e) = serde_json::to_string(&state).map_err(std::io::Error::other).and_then(|t| std::fs::write(&path, t)) {
        warn!("{}: {}", path.display(), e);
    }
    Ok(Json(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes() {
        let c = Control::default();
        assert_eq!((c.master(), c.sounds(), c.sound_gain()), (100, 100, 1.0));
        c.set_master(50);
        c.set_sounds(200);
        assert_eq!(c.sounds(), 100, "at most 100");
        c.set_sounds(40);
        assert!((c.sound_gain() - 0.2).abs() < 1e-6);
    }

    #[test]
    fn pause_and_resume() {
        let c = Control::default();
        assert!(!c.is_paused());
        let generation = c.stop_generation();
        assert!(c.pause());
        assert!(!c.pause(), "already paused");
        assert!(c.is_paused());
        assert!(c.stop_generation() > generation, "playing sounds are stopped");
        assert!(c.resume());
        assert!(!c.resume());
        assert!(!c.is_paused());
    }

    #[test]
    fn counts_playing_sounds() {
        let c = Control::default();
        c.sound_started();
        c.sound_started();
        assert_eq!(c.playing(), 2);
        c.sound_ended();
        c.sound_ended();
        c.sound_ended();
        assert_eq!(c.playing(), 0, "never below zero");
    }

    #[test]
    fn wrong_secrets_lock_the_address_for_a_while() {
        let t = AdminThrottle::new(3, Duration::from_secs(60));
        let ip = IpAddr::from([10, 0, 0, 1]);
        let other = IpAddr::from([10, 0, 0, 2]);
        let now = Instant::now();
        t.failed(ip, now);
        t.failed(ip, now);
        assert_eq!(t.locked(ip, now), None);
        t.failed(ip, now);
        assert_eq!(t.locked(ip, now), Some(60));
        assert_eq!(t.locked(other, now), None);
        assert_eq!(t.locked(ip, now + Duration::from_secs(61)), None, "lock ends");
        // after the lock the count starts again
        t.failed(ip, now + Duration::from_secs(61));
        assert_eq!(t.locked(ip, now + Duration::from_secs(61)), None);
        t.succeeded(ip);
        t.failed(ip, now + Duration::from_secs(62));
        t.failed(ip, now + Duration::from_secs(62));
        assert_eq!(t.locked(ip, now + Duration::from_secs(62)), None, "a correct secret clears the count");
    }

    #[test]
    fn throttle_can_be_disabled() {
        let t = AdminThrottle::new(0, Duration::from_secs(60));
        let ip = IpAddr::from([10, 0, 0, 1]);
        for _ in 0..10 { t.failed(ip, Instant::now()); }
        assert_eq!(t.locked(ip, Instant::now()), None);
    }
}
