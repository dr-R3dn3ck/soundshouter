//! The party engine: plays the queue on the music service.
//!
//! Once a second it asks the provider what is playing. When the requested song that
//! is playing has ended, it starts the next one (most votes first). Spotify's own queue
//! is not used, because entries there can neither be removed nor reordered through the
//! API; the engine starts each song itself. Songs that are not from the party queue
//! (the fallback playlist, Spotify autoplay, music the host started) are interrupted by
//! a request at the next song change or shortly before they end.
//!
//! It also lowers the music while a sound plays ("ducking", every 200 ms) and pauses
//! and resumes it with the admin pause of soundshouter.

use std::sync::Arc;
use std::time::{Duration, Instant};

use diesel::r2d2::{ConnectionManager, Pool};
use diesel::SqliteConnection;
use log::{info, warn};
use rocket::serde::Serialize;
use rocket::tokio;
use utoipa::ToSchema;

use super::{now_ms, store, Party, Playback, ProviderStatus, Track};
use crate::control::Control;
use crate::events::Events;

/// Requests for the engine from the API.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// an admin skips the current song
    Skip,
    /// an admin chose another fallback playlist
    Fallback,
}

/// What is playing, as the web app gets it.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct NowState {
    pub track: Option<Track>,
    pub position_ms: u32,
    pub playing: bool,
    /// id of the request that is playing (None: fallback, autoplay, nothing)
    pub request_id: Option<i32>,
    /// when position_ms was read (ms since 1970), for the progress bar
    pub at: u64,
    pub status: ProviderStatus,
}

/// A request that the engine started.
#[derive(Debug, Clone)]
struct Current {
    id: i32,
    uri: String,
    started: Instant,
    seen_playing: bool,
}

type DbPool = Pool<ConnectionManager<SqliteConnection>>;

/// A song counts as finished this close to its end.
const END_MARGIN_MS: u32 = 2000;
/// A requested song that never starts playing is given up after this time.
const START_TIMEOUT: Duration = Duration::from_secs(20);
/// After a failed start, wait before trying again.
const RETRY_AFTER: Duration = Duration::from_secs(5);
/// The music comes back up after the sounds have been quiet this long.
const UNDUCK_AFTER: Duration = Duration::from_millis(700);
const STATUS_EVERY: Duration = Duration::from_secs(5);
/// "Musik stoppen" fades the music out over this time before it pauses.
const FADE_OUT: Duration = Duration::from_secs(5);
/// A song with enough downvotes plays at least this long, then it is faded out ...
pub const MIN_PLAY_MS: u32 = 120_000;
/// ... over this time, and the next one starts.
const VOTE_OUT_FADE: Duration = Duration::from_secs(4);
/// Without autoplay, what starts this long after the last request ended is paused.
const AUTOPLAY_WINDOW: Duration = Duration::from_secs(20);

pub struct Engine {
    party: Arc<Party>,
    control: Arc<Control>,
    events: Events,
    pool: DbPool,
    current: Option<Current>,
    /// last song seen that is not from the party queue
    foreign_uri: Option<String>,
    paused_by_us: bool,
    /// music was playing when it was paused: resume it afterwards
    resume_needed: bool,
    /// request marked as playing when the engine started
    resume_candidate: Option<store::Entry>,
    /// "Musik stoppen": fading out since, then paused at volume 0
    fade_started: Option<Instant>,
    faded: bool,
    /// how long the music fades out before it stops
    pub fade: Duration,
    /// the playing song was voted out: fading out since
    vote_out: Option<Instant>,
    /// fade time for a voted out song (tests shorten it)
    pub vote_out_fade: Duration,
    /// a voted out song plays at least this long
    pub min_play_ms: u32,
    /// the last request ended (for pausing the autoplay of the service)
    request_ended: Option<Instant>,
    /// music is lowered for a sound
    ducking: bool,
    quiet_since: Option<Instant>,
    /// volume last sent to the player
    applied: Option<u8>,
    fallback_due: bool,
    retry_at: Option<Instant>,
    status_at: Option<Instant>,
    status: ProviderStatus,
}

impl Engine {
    pub fn new(party: Arc<Party>, control: Arc<Control>, events: Events, db_uri: &str) -> Self {
        let pool = Pool::builder().max_size(2)
            .connection_customizer(Box::new(crate::db::SqliteCustomizer))
            .build_unchecked(ConnectionManager::<SqliteConnection>::new(db_uri));
        Engine { party, control, events, pool, current: None, foreign_uri: None, paused_by_us: false, resume_needed: false, resume_candidate: None, fade_started: None, faded: false, fade: FADE_OUT, vote_out: None, vote_out_fade: VOTE_OUT_FADE, min_play_ms: MIN_PLAY_MS, request_ended: None,
                 ducking: false, quiet_since: None, applied: None, fallback_due: true, retry_at: None,
                 status_at: None, status: ProviderStatus::default() }
    }

    async fn db<T: Send + 'static>(&self, f: impl FnOnce(&mut SqliteConnection) -> diesel::QueryResult<T> + Send + 'static) -> Option<T> {
        let pool = self.pool.clone();
        let r = tokio::task::spawn_blocking(move || {
            let mut c = pool.get().map_err(|e| e.to_string())?;
            f(&mut c).map_err(|e| e.to_string())
        }).await;
        match r {
            Ok(Ok(v)) => Some(v),
            Ok(Err(e)) => { warn!("party: database: {}", e); None }
            Err(e) => { warn!("party: database task: {}", e); None }
        }
    }

    /// Runs until the process ends.
    pub async fn run(mut self) {
        // the request that was playing before a restart may still play (Soloist runs on)
        self.resume_candidate = self.db(|c| store::playing(c, "")).await.flatten();
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut duck = tokio::time::interval(Duration::from_millis(200));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        duck.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let party = self.party.clone();
        loop {
            tokio::select! {
                _ = tick.tick() => self.tick().await,
                _ = duck.tick() => self.duck().await,
                _ = party.wake.notified() => self.tick().await,
            }
        }
    }

    fn changed(&self, reason: &'static str) { self.events.party(reason); }

    /// One step: commands, pause, end of song, next song, fallback, state for the web app.
    pub async fn tick(&mut self) {
        let commands: Vec<Command> = std::mem::take(&mut *self.party.commands.lock().unwrap());
        let provider = self.party.provider.clone();

        if self.status_at.is_none_or(|t| t.elapsed() >= STATUS_EVERY) {
            let s = provider.status().await;
            if s != self.status {
                self.status = s;
                self.changed("status");
            }
            self.status_at = Some(Instant::now());
        }

        // admin pause of soundshouter (at once), or the music stopped in Admin > Party
        // (faded out first: `duck` lowers the volume, then it pauses)
        let stopped = self.party.is_stopped();
        if !stopped { self.fade_started = None; }
        if self.control.is_paused() || stopped {
            if !self.paused_by_us {
                if stopped && !self.control.is_paused() && !self.faded && self.party.now.lock().unwrap().playing {
                    let t = *self.fade_started.get_or_insert_with(Instant::now);
                    if t.elapsed() < self.fade { return; }
                    self.faded = true;
                }
                self.paused_by_us = true;
                self.resume_needed = self.party.now.lock().unwrap().playing;
                if self.resume_needed {
                    if let Err(e) = provider.pause().await { warn!("party: pause: {}", e); }
                }
                self.publish(None, true).await;
            }
            return;
        }
        if self.paused_by_us {
            self.paused_by_us = false;
            if self.faded {
                // back to the mixer volume before the music comes back
                self.faded = false;
                self.apply_volume().await;
            }
            if self.resume_needed || self.current.is_some() {
                if let Err(e) = provider.resume().await { warn!("party: resume: {}", e); }
            }
            self.resume_needed = false;
        }

        let mut pb = match provider.playback().await {
            Ok(pb) => pb,
            Err(e) => {
                self.publish(None, false).await;
                if self.status.connected {
                    warn!("party: player: {}", e);
                    self.status_at = None; // ask for the status again
                }
                return;
            }
        };
        if let Some(e) = self.resume_candidate.take() {
            if pb.as_ref().is_some_and(|p| p.track.uri == e.uri) {
                info!("party: request {} still plays after the restart", e.id);
                self.current = Some(Current { id: e.id, uri: e.uri, started: Instant::now() - START_TIMEOUT,
                                              seen_playing: pb.as_ref().is_some_and(|p| p.playing) });
            } else {
                let id = e.id;
                self.db(move |c| store::finish(c, id)).await;
            }
        }
        if let Some(ctx) = provider.playing_context() { self.party.learn_playlist(&ctx); }
        if let Some(v) = pb.as_ref().and_then(|p| p.volume) {
            // the player's volume at the start is the music level of the mixer
            self.party.init_music_volume(v);
        }

        let skip = commands.contains(&Command::Skip);
        let mut force_next = false;
        if skip {
            self.vote_out = None;
            match self.current.take() {
                Some(c) => {
                    info!("party: song {} skipped by an admin", c.id);
                    self.db(move |db| store::finish(db, c.id)).await;
                    force_next = true;
                    self.changed("queue");
                    // nothing comes next: stop the song
                    if self.next().await.is_none() {
                        let _ = provider.pause().await;
                        self.fallback_due = true;
                self.request_ended = Some(Instant::now());
                    self.request_ended = Some(Instant::now());
                        self.request_ended = Some(Instant::now());
                    }
                }
                None => {
                    if self.next().await.is_some() { force_next = true; } else { let _ = provider.skip().await; }
                }
            }
        }

        // a new fallback playlist: plays at once unless a request plays
        if commands.contains(&Command::Fallback) && self.current.is_none() && !self.party.is_stopped() {
            if let Some(fb) = self.party.fallback() {
                if self.next().await.is_none() {
                    match provider.play(&fb.uri).await {
                        Ok(()) => { info!("party: playing the new fallback playlist {}", fb.name); self.fallback_due = false; }
                        Err(e) => warn!("party: fallback playlist {}: {}", fb.uri, e),
                    }
                    pb = provider.playback().await.unwrap_or(pb);
                }
            }
        }

        // voted out: after MIN_PLAY_MS the song fades out and the next one starts
        if let Some(c) = self.current.clone() {
            match self.vote_out {
                None => {
                    let threshold = self.party.downvote_threshold();
                    let long_enough = pb.as_ref().is_some_and(|p| p.track.uri == c.uri && p.playing && p.position_ms >= self.min_play_ms);
                    if threshold > 0 && long_enough {
                        let id = c.id;
                        let downs = self.db(move |db| store::downvotes(db, id)).await.unwrap_or(0);
                        if downs >= threshold as i64 {
                            info!("party: request {} voted out ({} downvotes)", id, downs);
                            self.vote_out = Some(Instant::now());
                        }
                    }
                }
                Some(t) if t.elapsed() >= self.vote_out_fade => {
                    self.vote_out = None;
                    let _ = provider.pause().await;
                    self.apply_volume().await; // back up for the next song
                    self.current = None;
                    let id = c.id;
                    self.db(move |db| store::finish(db, id)).await;
                    self.changed("queue");
                    force_next = true;
                    self.fallback_due = true;
                self.request_ended = Some(Instant::now());
                    self.request_ended = Some(Instant::now());
                    pb = provider.playback().await.unwrap_or(pb);
                }
                Some(_) => {}
            }
        }

        // has the requested song ended?
        if let Some(c) = self.current.as_mut() {
            let ended = match &pb {
                Some(p) if p.track.uri == c.uri => {
                    if p.playing { c.seen_playing = true; }
                    let near_end = p.track.duration_ms > 0 && p.position_ms + END_MARGIN_MS >= p.track.duration_ms;
                    // stopped at the end; or back at 0 after it had played (some players
                    // rewind after the last song); or it never started
                    !p.playing && (near_end
                                   || (c.seen_playing && p.position_ms == 0 && c.started.elapsed() > Duration::from_secs(5))
                                   || (!c.seen_playing && c.started.elapsed() > START_TIMEOUT))
                }
                // another song or nothing: ours is over (unless it is just starting)
                _ => c.seen_playing || c.started.elapsed() > Duration::from_secs(8),
            };
            if ended {
                let id = c.id;
                self.current = None;
                self.db(move |db| store::finish(db, id)).await;
                self.changed("queue");
                force_next = true;
                self.fallback_due = true;
                self.request_ended = Some(Instant::now());
            }
        }

        // start the next request?
        if self.current.is_none() && self.retry_at.is_none_or(|t| Instant::now() >= t) {
            if let Some(next) = self.next().await {
                let start = force_next || match &pb {
                    None => true,
                    Some(p) if !p.playing => true,
                    Some(p) => {
                        let changed = self.foreign_uri.as_deref().is_some_and(|u| u != p.track.uri);
                        let near_end = p.track.duration_ms > 0 && p.position_ms + END_MARGIN_MS + 500 >= p.track.duration_ms;
                        changed || near_end
                    }
                };
                if start {
                    match provider.play(&next.uri).await {
                        Ok(()) => {
                            info!("party: playing request {} ({} – {}) of {}", next.id, next.artist, next.title, next.requested_by);
                            let id = next.id;
                            self.db(move |db| store::start(db, id)).await;
                            self.current = Some(Current { id, uri: next.uri.clone(), started: Instant::now(), seen_playing: false });
                            self.vote_out = None;
                            self.foreign_uri = None;
                            self.fallback_due = false;
                            self.retry_at = None;
                            pb = Some(Playback { track: entry_track(&next), position_ms: 0, playing: true, volume: None });
                            self.changed("queue");
                        }
                        Err(e) => {
                            warn!("party: could not play {}: {}", next.uri, e);
                            self.retry_at = Some(Instant::now() + RETRY_AFTER);
                        }
                    }
                }
            } else if !self.party.autoplay() && self.party.fallback().is_none() && self.request_ended.is_some() {
                // "Stille": what the service plays on its own after the last request
                // (Spotify autoplay) is paused
                if pb.as_ref().is_some_and(|p| p.playing) {
                    info!("party: queue is empty, no fallback: pausing the autoplay of the service");
                    let _ = provider.pause().await;
                    self.request_ended = None;
                } else if self.request_ended.is_some_and(|t| t.elapsed() > AUTOPLAY_WINDOW) {
                    self.request_ended = None;
                }
                self.fallback_due = false;
            } else if self.fallback_due && pb.as_ref().is_none_or(|p| !p.playing) {
                if let Some(fb) = self.party.fallback().map(|p| p.uri) {
                    match provider.play(&fb).await {
                        Ok(()) => info!("party: queue is empty, playing the fallback playlist"),
                        Err(e) => warn!("party: fallback playlist {}: {}", fb, e),
                    }
                }
                self.fallback_due = false;
            }
        }
        if self.current.is_none() {
            self.foreign_uri = pb.as_ref().filter(|p| p.playing).map(|p| p.track.uri.clone());
        }
        self.publish(pb, false).await;
    }

    async fn next(&self) -> Option<store::Entry> {
        self.db(store::next).await.flatten()
    }

    /// Stores what is playing and tells the browsers when the song or play state changed.
    async fn publish(&mut self, pb: Option<Playback>, paused: bool) {
        let request_id = self.current.as_ref().map(|c| c.id);
        let mut now = self.party.now.lock().unwrap();
        let next = match pb {
            Some(p) => NowState { position_ms: p.position_ms, playing: p.playing && !paused, track: Some(p.track),
                                  request_id, at: now_ms(), status: self.status.clone() },
            None if paused => NowState { playing: false, at: now_ms(), status: self.status.clone(), ..now.clone() },
            None => NowState { request_id, at: now_ms(), status: self.status.clone(), ..NowState::default() },
        };
        let notable = next.track.as_ref().map(|t| &t.uri) != now.track.as_ref().map(|t| &t.uri)
            || next.playing != now.playing || next.request_id != now.request_id
            // a jump (seek) of more than 3 s
            || (next.position_ms as i64 - (now.position_ms as i64 + (next.at as i64 - now.at as i64))).abs() > 3000 && next.playing;
        *now = next;
        drop(now);
        if notable { self.changed("now"); }
    }

    /// Sets the music volume: mixer level × main volume, lowered while a sound plays
    /// and raised again a moment after the sounds are quiet. Runs every 200 ms; only
    /// changes are sent to the player.
    pub async fn duck(&mut self) {
        if self.party.music_volume().is_none() { return } // level not known yet
        let percent = self.party.duck_percent();
        let sound = self.control.playing() > 0;
        if sound && percent < 100 {
            self.quiet_since = None;
            if !self.ducking && self.party.now.lock().unwrap().playing { self.ducking = true; }
        } else if self.ducking {
            let since = *self.quiet_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= UNDUCK_AFTER || percent >= 100 {
                self.ducking = false;
                self.quiet_since = None;
            }
        }
        self.apply_volume().await;
    }

    /// Sends the volume to the player if it changed: level × main volume × ducking × fade.
    async fn apply_volume(&mut self) {
        let Some(music) = self.party.music_volume() else { return };
        let mut target = music as f32 * self.control.master() as f32 / 100.0;
        if self.ducking { target = target * self.party.duck_percent() as f32 / 100.0; }
        if let Some(t) = self.vote_out {
            target *= (1.0 - t.elapsed().as_secs_f32() / self.vote_out_fade.as_secs_f32().max(0.001)).max(0.0);
        }
        if self.faded {
            target = 0.0;
        } else if let Some(t) = self.fade_started {
            let left = 1.0 - t.elapsed().as_secs_f32() / self.fade.as_secs_f32().max(0.001);
            if left <= 0.0 { self.party.wake.notify_one(); } // faded out: the tick pauses now
            target *= left.max(0.0);
        }
        let target = target.round() as u8;
        if self.applied != Some(target) {
            match self.party.provider.set_volume(target).await {
                Ok(()) => self.applied = Some(target),
                Err(e) => warn!("party: volume: {}", e),
            }
        }
    }
}

fn entry_track(e: &store::Entry) -> Track {
    Track { uri: e.uri.clone(), title: e.title.clone(), artist: e.artist.clone(), album: e.album.clone(),
            image_url: e.image_url.clone(), duration_ms: e.duration_ms.max(0) as u32, link: e.link.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::demo::Demo;
    use crate::party::MusicProvider;
    use crate::party::secrets::Secrets;
    use crate::test_util::TestDb;

    struct Setup {
        db: TestDb,
        demo: Arc<Demo>,
        party: Arc<Party>,
        control: Arc<Control>,
        engine: Engine,
    }

    fn setup(fallback: Option<&str>) -> Setup {
        let db = TestDb::new();
        let demo = Arc::new(Demo::default());
        let mut conf = crate::config::Party::default();
        conf.fallback_playlist = fallback.map(str::to_string);
        let party = Arc::new(Party::new(conf, demo.clone(), Arc::new(Secrets::new([0; 32], &db.uri)), None));
        let control = Arc::new(Control::default());
        let engine = Engine::new(party.clone(), control.clone(), Events::default(), &db.uri);
        Setup { db, demo, party, control, engine }
    }

    fn request(s: &Setup, n: u32, nick: &str) -> i32 {
        let t = crate::party::demo::catalog()[n as usize - 1].clone();
        store::request(&mut s.db.conn(), "demo", &t, nick, 0).unwrap().id
    }

    fn calls(s: &Setup) -> Vec<String> { std::mem::take(&mut *s.demo.calls.lock().unwrap()) }

    #[rocket::async_test]
    async fn plays_the_queue_in_vote_order() {
        let mut s = setup(None);
        s.engine.tick().await;
        assert!(calls(&s).is_empty(), "nothing requested, no fallback");

        let a = request(&s, 1, "Anna");
        let b = request(&s, 2, "Ben");
        store::vote(&mut s.db.conn(), b, "Cem").unwrap();
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:02"], "most votes first");
        assert_eq!(store::playing(&mut s.db.conn(), "").unwrap().unwrap().id, b);
        let now = s.party.now.lock().unwrap().clone();
        assert_eq!((now.request_id, now.playing), (Some(b), true));
        assert_eq!(now.track.unwrap().title, "Kabelsalat");

        // still playing: nothing happens
        s.engine.tick().await;
        assert!(calls(&s).is_empty());

        s.demo.finish_song();
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:01"]);
        assert_eq!(store::history(&mut s.db.conn(), 10).unwrap()[0].id, b);
        assert_eq!(store::playing(&mut s.db.conn(), "").unwrap().unwrap().id, a);

        s.demo.finish_song();
        s.engine.tick().await;
        assert!(calls(&s).is_empty());
        assert!(store::playing(&mut s.db.conn(), "").unwrap().is_none());
        assert_eq!(s.party.now.lock().unwrap().request_id, None);
    }

    #[rocket::async_test]
    async fn a_song_paused_by_the_host_is_not_skipped() {
        let mut s = setup(None);
        request(&s, 1, "Anna");
        request(&s, 2, "Ben");
        s.engine.tick().await;
        s.engine.tick().await;
        calls(&s);
        s.demo.pause().await.unwrap(); // in the middle of the song
        calls(&s);
        s.engine.tick().await;
        assert!(calls(&s).is_empty());
    }

    #[rocket::async_test]
    async fn fallback_playlist_runs_when_nobody_requested_and_is_interrupted_at_the_song_change() {
        let mut s = setup(Some("demo:playlist:party"));
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:playlist:party"]);
        s.engine.tick().await;
        assert!(calls(&s).is_empty(), "started once");

        // a request waits until the fallback song changes
        request(&s, 5, "Anna");
        s.engine.tick().await;
        assert!(calls(&s).is_empty());
        s.demo.play("demo:track:03").await.unwrap(); // next song of the playlist
        calls(&s);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:05"]);

        // queue empty again after the song: back to the fallback
        s.demo.finish_song();
        s.engine.tick().await;
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:playlist:party"]);
    }

    #[rocket::async_test]
    async fn admins_stop_and_start_the_music() {
        let mut s = setup(Some("demo:playlist:party"));
        s.engine.fade = Duration::ZERO;
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:playlist:party"]);
        s.engine.tick().await;

        // stop: the fallback pauses, requests wait
        assert!(s.party.set_stopped(true));
        assert!(!s.party.set_stopped(true), "stopped already");
        s.engine.tick().await;
        request(&s, 4, "Anna");
        s.engine.tick().await;
        assert_eq!(calls(&s), ["pause"]);
        assert!(!s.party.now.lock().unwrap().playing);

        // start: the paused music resumes, the request follows at the next song change
        s.party.set_stopped(false);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["volume 80", "resume"], "faded out (at once): volume back first");
        s.demo.finish_song();
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:04"]);

        // stopped while nothing plays: start plays the next request right away
        let mut s = setup(None);
        s.engine.fade = Duration::ZERO;
        s.party.set_stopped(true);
        s.engine.tick().await;
        request(&s, 6, "Ben");
        s.engine.tick().await;
        assert!(calls(&s).is_empty(), "nothing was playing: nothing to pause");
        s.party.set_stopped(false);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:06"]);
    }

    #[rocket::async_test]
    async fn stopping_fades_the_music_out_first() {
        let mut s = setup(None);
        s.engine.fade = Duration::from_millis(400);
        request(&s, 1, "Anna");
        s.engine.tick().await;
        s.engine.tick().await; // volume 80 known
        s.engine.duck().await;
        calls(&s);

        s.party.set_stopped(true);
        s.engine.tick().await; // starts the fade, no pause yet
        tokio::time::sleep(Duration::from_millis(200)).await;
        s.engine.duck().await;
        let c = calls(&s);
        assert_eq!(c.len(), 1, "{:?}", c);
        let v: u32 = c[0].strip_prefix("volume ").unwrap().parse().unwrap();
        assert!((20..=60).contains(&v), "half way down: {}", v);
        s.engine.tick().await;
        assert!(calls(&s).is_empty(), "still fading");

        tokio::time::sleep(Duration::from_millis(250)).await;
        s.engine.duck().await;
        assert_eq!(calls(&s), ["volume 0"]);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["pause"]);
        s.engine.duck().await;
        assert!(calls(&s).is_empty(), "stays at 0 while stopped");

        // start: the volume comes back before the music
        s.party.set_stopped(false);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["volume 80", "resume"]);

        // started again while fading: nothing pauses, the volume returns
        s.party.set_stopped(true);
        s.engine.tick().await;
        tokio::time::sleep(Duration::from_millis(150)).await;
        s.engine.duck().await;
        s.party.set_stopped(false);
        s.engine.tick().await;
        s.engine.duck().await;
        let c = calls(&s);
        assert_eq!(c.last().map(String::as_str), Some("volume 80"), "{:?}", c);
        assert!(!c.contains(&"pause".to_string()));
    }

    #[rocket::async_test]
    async fn admins_choose_the_fallback_playlist() {
        let mut s = setup(None);
        s.engine.tick().await;
        assert!(calls(&s).is_empty());
        s.party.set_fallback(Some(crate::party::Playlist { uri: "demo:playlist:chill".into(), name: "Chill".into(), ..Default::default() }));
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:playlist:chill"], "at once");
        // another one replaces it at once too
        s.party.set_fallback(Some(crate::party::Playlist { uri: "demo:playlist:party".into(), name: "Party".into(), ..Default::default() }));
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:playlist:party"]);
        // but not a request that plays
        request(&s, 3, "Anna");
        s.demo.finish_song();
        s.engine.tick().await;
        calls(&s);
        s.party.set_fallback(Some(crate::party::Playlist { uri: "demo:playlist:chill".into(), name: "Chill".into(), ..Default::default() }));
        s.engine.tick().await;
        assert!(calls(&s).is_empty());
    }

    #[rocket::async_test]
    async fn a_playing_song_is_voted_out_after_two_minutes() {
        let mut s = setup(None);
        s.engine.vote_out_fade = Duration::from_millis(200);
        s.engine.min_play_ms = 20_000; // the demo songs are shorter than two minutes
        let a = request(&s, 1, "Anna");
        request(&s, 2, "Ben");
        s.engine.tick().await;
        s.engine.tick().await; // learns the volume (80)
        s.engine.duck().await;
        calls(&s);
        for n in ["X", "Y", "Z"] { store::downvote(&mut s.db.conn(), a, n, 3).unwrap(); }
        s.engine.tick().await;
        assert!(calls(&s).is_empty(), "plays at least two minutes");

        s.demo.seek(21_000);
        s.engine.tick().await; // fade starts
        tokio::time::sleep(Duration::from_millis(100)).await;
        s.engine.duck().await;
        let c = calls(&s);
        assert!(c.len() == 1 && c[0] != "volume 80" && c[0].starts_with("volume "), "{:?}", c);
        tokio::time::sleep(Duration::from_millis(150)).await;
        s.engine.tick().await;
        assert_eq!(calls(&s), ["pause", "volume 80", "play demo:track:02"]);
        assert_eq!(store::history(&mut s.db.conn(), 10).unwrap()[0].id, a);

        // threshold 0: never voted out
        s.party.set_downvote_threshold(0);
        let b = store::playing(&mut s.db.conn(), "").unwrap().unwrap().id;
        for n in ["X", "Y", "Z"] { store::downvote(&mut s.db.conn(), b, n, 0).unwrap(); }
        s.demo.seek(21_000);
        s.engine.tick().await;
        tokio::time::sleep(Duration::from_millis(250)).await;
        s.engine.tick().await;
        assert!(calls(&s).iter().all(|c| !c.starts_with("play")));
    }

    #[rocket::async_test]
    async fn without_autoplay_the_music_stops_after_the_last_request() {
        let mut s = setup(None);
        s.party.set_autoplay(false);
        request(&s, 1, "Anna");
        s.engine.tick().await;
        s.engine.tick().await;
        calls(&s);
        s.demo.finish_song();
        s.engine.tick().await;
        // the service starts something on its own (autoplay)
        s.demo.play("demo:track:09").await.unwrap();
        calls(&s);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["pause"]);
        // with autoplay it keeps playing
        s.party.set_autoplay(true);
        request(&s, 2, "Ben");
        s.engine.tick().await;
        s.engine.tick().await;
        s.demo.finish_song();
        s.engine.tick().await;
        s.demo.play("demo:track:09").await.unwrap();
        calls(&s);
        s.engine.tick().await;
        assert!(calls(&s).is_empty());
    }

    #[test]
    fn names_of_added_playlists_are_learned() {
        let s = setup(None);
        let bare = crate::party::Playlist { uri: "spotify:playlist:mix".into(), name: "spotify:playlist:mix".into(), ..Default::default() };
        s.party.save_playlist(bare);
        s.party.learn_playlist(&crate::party::Playlist { uri: "spotify:playlist:mix".into(), name: "Daily Mix 1".into(),
                                                         image_url: Some("https://i".into()), ..Default::default() });
        let list = s.party.saved_playlists();
        assert_eq!((list[0].name.as_str(), list[0].image_url.as_deref()), ("Daily Mix 1", Some("https://i")));
        // a name that is there is kept
        s.party.learn_playlist(&crate::party::Playlist { uri: "spotify:playlist:mix".into(), name: "Anders".into(), ..Default::default() });
        assert_eq!(s.party.saved_playlists()[0].name, "Daily Mix 1");
    }

    #[rocket::async_test]
    async fn admin_skip_and_pause() {
        let mut s = setup(None);
        let a = request(&s, 1, "Anna");
        request(&s, 2, "Ben");
        s.engine.tick().await;
        calls(&s);

        s.party.command(Command::Skip);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:02"]);
        assert_eq!(store::history(&mut s.db.conn(), 10).unwrap()[0].id, a);

        // soundshouter paused by an admin: the music pauses and resumes with it
        s.control.pause();
        s.engine.tick().await;
        s.engine.tick().await;
        assert_eq!(calls(&s), ["pause"]);
        assert!(!s.party.now.lock().unwrap().playing);
        s.control.resume();
        s.engine.tick().await;
        assert_eq!(calls(&s), ["resume"]);
        assert!(s.party.now.lock().unwrap().playing);

        // skipping the last song stops the music
        s.party.command(Command::Skip);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["pause"]);
        // skipping a song that is not a request asks the service to skip
        s.demo.play("demo:track:09").await.unwrap();
        calls(&s);
        s.party.command(Command::Skip);
        s.engine.tick().await;
        assert_eq!(calls(&s), ["skip"]);
    }

    #[rocket::async_test]
    async fn music_is_lowered_while_a_sound_plays() {
        let mut s = setup(None);
        request(&s, 1, "Anna");
        s.engine.tick().await;
        s.engine.tick().await; // learns the volume (80)
        s.engine.duck().await;
        calls(&s);
        s.control.sound_started();
        s.engine.duck().await;
        s.engine.duck().await;
        assert_eq!(calls(&s), ["volume 28"], "35 % of 80, once");
        s.control.sound_ended();
        s.engine.duck().await;
        assert!(calls(&s).is_empty(), "waits a moment before it comes back");
        tokio::time::sleep(UNDUCK_AFTER + Duration::from_millis(50)).await;
        s.engine.duck().await;
        assert_eq!(calls(&s), ["volume 80"]);

        // mixer: music level and main volume multiply, ducking on top
        s.party.set_music_volume(60);
        s.control.set_master(50);
        s.engine.duck().await;
        assert_eq!(calls(&s), ["volume 30"]);
        s.party.set_duck_percent(50);
        s.control.sound_started();
        s.engine.duck().await;
        assert_eq!(calls(&s), ["volume 15"]);
        s.control.sound_ended();
        s.party.set_duck_percent(100); // ducking off: back up at once
        s.engine.duck().await;
        assert_eq!(calls(&s), ["volume 30"]);
    }

    #[rocket::async_test]
    async fn a_request_that_still_plays_after_a_restart_is_kept() {
        let mut s = setup(None);
        let a = request(&s, 1, "Anna");
        let b = request(&s, 2, "Ben");
        store::start(&mut s.db.conn(), a).unwrap();
        s.demo.play("demo:track:01").await.unwrap(); // Soloist played on
        calls(&s);
        s.engine.resume_candidate = store::playing(&mut s.db.conn(), "").unwrap();
        s.engine.tick().await;
        assert!(calls(&s).is_empty(), "not interrupted");
        assert_eq!(s.party.now.lock().unwrap().request_id, Some(a));
        s.demo.finish_song();
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:02"]);
        assert_eq!(store::playing(&mut s.db.conn(), "").unwrap().unwrap().id, b);

        // a request that does not play any more counts as played
        let mut s = setup(None);
        let a = request(&s, 1, "Anna");
        store::start(&mut s.db.conn(), a).unwrap();
        s.engine.resume_candidate = store::playing(&mut s.db.conn(), "").unwrap();
        s.engine.tick().await;
        assert_eq!(store::history(&mut s.db.conn(), 10).unwrap()[0].id, a);
    }

    #[rocket::async_test]
    async fn the_volume_is_not_touched_before_the_player_reported_it() {
        let mut s = setup(None);
        s.engine.duck().await;
        assert!(calls(&s).is_empty());
        assert_eq!(s.party.music_volume(), None);
    }

    #[rocket::async_test]
    async fn a_failed_start_is_retried_later() {
        let mut s = setup(None);
        let t = Track { uri: "demo:track:99".into(), title: "Gibt es nicht".into(), ..Default::default() };
        store::request(&mut s.db.conn(), "demo", &t, "Anna", 0).unwrap();
        s.engine.tick().await;
        s.engine.tick().await;
        assert_eq!(calls(&s), ["play demo:track:99"], "not again right away");
        assert_eq!(store::queue(&mut s.db.conn(), "").unwrap().len(), 1, "stays in the queue");
    }
}
