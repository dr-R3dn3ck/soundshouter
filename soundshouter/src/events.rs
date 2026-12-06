//! Live events for the web app (the ticker): "<nick>: <sound>" for every accepted
//! play request, pushed to all browsers with Server-Sent Events on `/api/v1/events`.
//!
//! Why SSE and not MQTT over WebSocket: browsers cannot speak MQTT over TCP, and a
//! WebSocket listener in rumqttd would need its own port and config. SSE runs over
//! the existing HTTP server, is one-way (all we need), reconnects by itself in the
//! browser (`EventSource`) and needs no extra crate. The web app's ETag/caching only
//! applies to the embedded files, not to `/api`.

use std::net::IpAddr;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use diesel::prelude::*;
use rocket::response::stream::{Event, EventStream};
use rocket::serde::Serialize;
use rocket::tokio::select;
use rocket::tokio::sync::broadcast;
use rocket::{get, Shutdown, State};
use utoipa::ToSchema;

use crate::control::{Control, ControlEvent};
use crate::db::Db;
use crate::leaderboard::{Limiter, Nick};

/// Per client IP at most one event within this time (playing is not limited).
const EVENT_INTERVAL: Duration = Duration::from_millis(300);
const MAX_NAME: usize = 50;

#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct PlayEvent {
    /// nickname, "Gast" without one
    pub nick: String,
    pub sound_id: u32,
    pub name: String,
    /// "shout" (SHOUT button) or "game" (speaker block in the jump'n'run)
    pub source: &'static str,
    /// milliseconds since 1970
    pub at: u64,
}

/// A sound was withdrawn, restored, changed or deleted by an admin: browsers reload
/// their sound list (event `sounds`).
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct SoundChange {
    pub sound_id: i32,
    /// hidden, shown, changed or deleted
    pub change: &'static str,
}

/// The party queue or what is playing changed: browsers reload `/party` (event `party`).
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct PartyEvent {
    /// queue, now or status
    pub reason: &'static str,
}

/// Uploads waiting for approval (event `uploads`): admins get a notice.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct UploadsEvent {
    /// uploads waiting for approval
    pub pending: i64,
    /// a new upload came in (false: one was approved or rejected)
    pub new: bool,
}

/// Broadcast channels of play events, sound changes, pause/resume and the party
/// (managed by Rocket; the party engine has a clone).
#[derive(Clone)]
pub struct Events(broadcast::Sender<PlayEvent>, broadcast::Sender<SoundChange>, broadcast::Sender<ControlEvent>,
                  broadcast::Sender<PartyEvent>, broadcast::Sender<UploadsEvent>, broadcast::Sender<crate::ticker::TickerLines>);

impl Default for Events {
    fn default() -> Self {
        Events(broadcast::channel(64).0, broadcast::channel(16).0, broadcast::channel(16).0, broadcast::channel(32).0, broadcast::channel(16).0, broadcast::channel(4).0)
    }
}

impl Events {
    pub fn subscribe(&self) -> broadcast::Receiver<PlayEvent> { self.0.subscribe() }
    pub fn send(&self, e: PlayEvent) { let _ = self.0.send(e); }
    pub fn subscribe_changes(&self) -> broadcast::Receiver<SoundChange> { self.1.subscribe() }
    pub fn changed(&self, sound_id: i32, change: &'static str) { let _ = self.1.send(SoundChange { sound_id, change }); }
    pub fn subscribe_control(&self) -> broadcast::Receiver<ControlEvent> { self.2.subscribe() }
    /// playback was paused or resumed by an admin
    pub fn control(&self, paused: bool) { let _ = self.2.send(ControlEvent { paused }); }
    pub fn subscribe_party(&self) -> broadcast::Receiver<PartyEvent> { self.3.subscribe() }
    pub fn party(&self, reason: &'static str) { let _ = self.3.send(PartyEvent { reason }); }
    pub fn subscribe_uploads(&self) -> broadcast::Receiver<UploadsEvent> { self.4.subscribe() }
    pub fn uploads(&self, pending: i64, new: bool) { let _ = self.4.send(UploadsEvent { pending, new }); }
    pub fn subscribe_ticker(&self) -> broadcast::Receiver<crate::ticker::TickerLines> { self.5.subscribe() }
    /// an admin changed the fixed ticker texts
    pub fn ticker(&self, lines: Vec<String>) { let _ = self.5.send(crate::ticker::TickerLines { lines }); }
}

/// No control characters, at most 50 characters.
pub fn clean_text(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(MAX_NAME).collect::<String>().trim().to_string()
}

/// Announces an accepted play request (looks up the sound name).
pub async fn announce(db: &Db, events: &Events, limiter: &Limiter, ip: Option<IpAddr>,
                      sound_id: u32, nick: &Nick, source: &'static str) {
    if !limiter.allow(ip, "event", EVENT_INTERVAL, Instant::now()) {
        return;
    }
    let id = sound_id as i32;
    let name: Option<String> = db.run(move |c| {
        use crate::db::schema::sound::dsl;
        dsl::sound.find(id).select(dsl::name).first::<String>(c).optional()
    }).await.ok().flatten();
    let Some(name) = name else { return };
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    events.send(PlayEvent {
        nick: nick.0.as_deref().map(clean_text).filter(|n| !n.is_empty()).unwrap_or_else(|| "Gast".to_string()),
        sound_id,
        name: clean_text(&name),
        source,
        at,
    });
}

#[utoipa::path(
    get,
    path = "/api/v1/events",
    responses((status = OK, description = "Server-Sent Events: `play` with a PlayEvent as JSON for every accepted play request, `sounds` with a SoundChange when an admin changes a sound, `control` with a ControlEvent at the start and when playback is paused or resumed, `party` with a PartyEvent when the party queue or the song changes, `uploads` with an UploadsEvent when an upload comes in or is decided, `ticker` with the new fixed ticker texts",
               content_type = "text/event-stream", body = PlayEvent))
)]
#[get("/events")]
pub fn events(events: &State<Events>, control: &State<std::sync::Arc<Control>>, mut shutdown: Shutdown) -> EventStream![] {
    let mut rx = events.subscribe();
    let mut changes = events.subscribe_changes();
    let mut controls = events.subscribe_control();
    let mut party = events.subscribe_party();
    let mut uploads = events.subscribe_uploads();
    let mut ticker = events.subscribe_ticker();
    let paused = control.is_paused();
    EventStream! {
        // a browser that connects (or reconnects) learns the current state first
        yield Event::json(&ControlEvent { paused }).event("control");
        loop {
            let ev = select! {
                msg = rx.recv() => match msg {
                    Ok(ev) => Event::json(&ev).event("play"),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                msg = changes.recv() => match msg {
                    Ok(ch) => Event::json(&ch).event("sounds"),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                msg = controls.recv() => match msg {
                    Ok(c) => Event::json(&c).event("control"),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                msg = party.recv() => match msg {
                    Ok(p) => Event::json(&p).event("party"),
                    Err(broadcast::error::RecvError::Lagged(_)) => Event::json(&PartyEvent { reason: "queue" }).event("party"),
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                msg = ticker.recv() => match msg {
                    Ok(t) => Event::json(&t).event("ticker"),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                msg = uploads.recv() => match msg {
                    Ok(u) => Event::json(&u).event("uploads"),
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                _ = &mut shutdown => break,
            };
            yield ev;
        }
    }.heartbeat(Duration::from_secs(15))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cleaned() {
        assert_eq!(clean_text("  vader\n\u{7}  "), "vader");
        assert_eq!(clean_text(&"x".repeat(80)).len(), 50);
    }
}
