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

/// Broadcast channel of play events (managed by Rocket).
pub struct Events(broadcast::Sender<PlayEvent>);

impl Default for Events {
    fn default() -> Self { Events(broadcast::channel(64).0) }
}

impl Events {
    pub fn subscribe(&self) -> broadcast::Receiver<PlayEvent> { self.0.subscribe() }
    pub fn send(&self, e: PlayEvent) { let _ = self.0.send(e); }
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
    responses((status = OK, description = "Server-Sent Events: `play` with a PlayEvent as JSON for every accepted play request",
               content_type = "text/event-stream", body = PlayEvent))
)]
#[get("/events")]
pub fn events(events: &State<Events>, mut shutdown: Shutdown) -> EventStream![] {
    let mut rx = events.subscribe();
    EventStream! {
        loop {
            let ev = select! {
                msg = rx.recv() => match msg {
                    Ok(ev) => ev,
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                _ = &mut shutdown => break,
            };
            yield Event::json(&ev).event("play");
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
