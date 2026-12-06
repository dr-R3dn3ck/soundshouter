use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel::{ExpressionMethods, QueryDsl, SqliteConnection};
use diesel::prelude::*;
use rodio;
use rumqttc::{Client, Event, Incoming, MqttOptions, QoS};
use std::fs::File;
use std::io::BufReader;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use std::{thread};
use std::path::PathBuf;
use log::{debug, error, info, warn};
use crate::control::Control;
use crate::db::models::{PSound};

type DbCon = PooledConnection<ConnectionManager<SqliteConnection>>;

/// Decoded sound as handed to an [`AudioOutput`]. It counts as "playing" in [`Control`]
/// until it is dropped, and ends early when playback is stopped (pause).
pub struct SoundSource {
    inner: rodio::Decoder<BufReader<File>>,
    control: Arc<Control>,
    generation: u64,
}

impl SoundSource {
    fn new(inner: rodio::Decoder<BufReader<File>>, control: Arc<Control>) -> Self {
        control.sound_started();
        let generation = control.stop_generation();
        SoundSource { inner, control, generation }
    }
}

impl Drop for SoundSource {
    fn drop(&mut self) {
        self.control.sound_ended();
    }
}

impl Iterator for SoundSource {
    type Item = rodio::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.control.stop_generation() != self.generation {
            return None;
        }
        let gain = self.control.sound_gain();
        self.inner.next().map(|s| if gain < 1.0 { s * gain } else { s })
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, self.inner.size_hint().1)
    }
}

impl rodio::Source for SoundSource {
    fn current_span_len(&self) -> Option<usize> { self.inner.current_span_len() }
    fn channels(&self) -> rodio::ChannelCount { self.inner.channels() }
    fn sample_rate(&self) -> rodio::SampleRate { self.inner.sample_rate() }
    fn total_duration(&self) -> Option<Duration> { self.inner.total_duration() }
}

/// Token bucket for the number of sounds started per second.
pub(crate) struct StartRate {
    tokens: f64,
    last: Instant,
}

/// Where decoded sounds are played. The production implementation is
/// [`RodioOutput`]; tests use a silent implementation, so no audio hardware is needed.
pub trait AudioOutput {
    /// Starts playing `source` without blocking (sounds may overlap).
    fn play(&self, source: SoundSource) -> Result<(), String>;
}

/// Plays sounds on the default audio device of the system.
pub struct RodioOutput {
    // the device sink must be kept alive for as long as sounds are played
    sink: rodio::MixerDeviceSink,
}

impl RodioOutput {
    pub fn try_default() -> Result<Self, String> {
        let mut sink = rodio::DeviceSinkBuilder::open_default_sink().map_err(|e| e.to_string())?;
        sink.log_on_drop(false);
        Ok(RodioOutput { sink })
    }
}

impl AudioOutput for RodioOutput {
    fn play(&self, source: SoundSource) -> Result<(), String> {
        // the mixer plays all added sources at the same time (sounds may overlap)
        self.sink.mixer().add(source);
        Ok(())
    }
}

pub struct AudioPlayer {
    pub(crate) db_url: String,
    pub(crate) sound_dir: PathBuf,
    pub(crate) queue_client_id: String,
    pub(crate) queue_ip: String,
    pub(crate) queue_port: u16,
    pub(crate) queue_topic: String,
    pub(crate) queue_keepalive: u64,
    /// user name and password, if the broker asks for a login
    pub(crate) queue_credentials: Option<(String, String)>,
    /// pause state and the number of playing sounds, shared with the API
    pub(crate) control: Arc<Control>,
    /// sounds that may play at the same time (0 = no limit)
    pub(crate) max_concurrent: usize,
    /// sounds started per second, burst of twice that (0 = no limit)
    pub(crate) max_per_second: u32,
    pub(crate) rate: Mutex<Option<StartRate>>,
}

impl Default for AudioPlayer {
    fn default() -> Self {
        AudioPlayer {
            db_url: "".to_string(),
            sound_dir: PathBuf::new(),
            queue_client_id: "0".to_string(),
            queue_ip: "127.0.0.1".to_string(),
            queue_port: 1883,
            queue_topic: "".to_string(),
            queue_keepalive: 10,
            queue_credentials: None,
            control: Arc::new(Control::default()),
            max_concurrent: 8,
            max_per_second: 0,
            rate: Mutex::new(None),
        }
    }
}

impl AudioPlayer {
    fn increment_play_count(&self, sound_id: u32, con: &mut DbCon) {
        use crate::db::schema::sound::dsl::*;

        let res = diesel::update(sound)
            .filter(id.eq(sound_id as i32))
            .set(play_count.eq(play_count + 1))
            .execute(con);

        match res {
            Err(e) => {
                error!("error updating play count: {}", e);
            }
            _ => {}
        }
    }

    fn load_audio(&self, sound_id: u32, con: &mut DbCon) -> Option<File> {
        use crate::db::schema::sound;

        let snd_lst: Vec<PSound> = if let Ok(snd) = sound::dsl::sound
            .filter(sound::dsl::id.eq(sound_id as i32))
            .filter(sound::dsl::hidden.eq(false)) // withdrawn by an admin
            .select(PSound::as_select())
            .load(con) {
            snd
        } else {
            error!("couldn't load sound {}", sound_id);
            return None;
        };


        debug!("{:?}", &snd_lst);
        match snd_lst.first() {
            Some(_sound) => {
                let pth = self.sound_dir.join(&_sound.path);
                if let Ok(file) = File::open(&pth) {
                    Some(file)
                } else {
                    error!("couldn't open file of sound {} {:?}", sound_id, pth);
                    None
                }
            },
            None => {
                error!("sound {} not in database", sound_id);
                None
            }
        }
    }

    /// Decodes the file and hands it to the output. Returns false (and logs) if the
    /// file is not a supported audio format or the output fails.
    fn play_audio(&self, sound_id: u32, file: File, output: &dyn AudioOutput) -> bool {
        let source = match rodio::Decoder::new(BufReader::new(file)) {
            Ok(source) => SoundSource::new(source, self.control.clone()),
            Err(e) => {
                error!("couldn't decode sound {}: {}", sound_id, e);
                return false;
            }
        };
        match output.play(source) {
            Ok(()) => true,
            Err(e) => {
                error!("couldn't play sound {}: {}", sound_id, e);
                false
            }
        }
    }

    /// May another sound start now? Applies the pause and the player limits, which
    /// also cover messages that reach the broker directly (not through the API).
    fn admit(&self, id: u32, now: Instant) -> bool {
        if self.control.is_paused() {
            debug!("paused: sound {} dropped", id);
            return false;
        }
        if self.max_concurrent > 0 && self.control.playing() >= self.max_concurrent {
            warn!("{} sounds are playing already: sound {} dropped", self.max_concurrent, id);
            return false;
        }
        if self.max_per_second > 0 {
            let per_second = self.max_per_second as f64;
            let burst = per_second * 2.0;
            let mut rate = self.rate.lock().unwrap();
            let r = rate.get_or_insert(StartRate { tokens: burst, last: now });
            r.tokens = (r.tokens + now.saturating_duration_since(r.last).as_secs_f64() * per_second).min(burst);
            r.last = now;
            if r.tokens < 1.0 {
                warn!("more than {} sounds per second: sound {} dropped", self.max_per_second, id);
                return false;
            }
            r.tokens -= 1.0;
        }
        true
    }

    /// Plays a sound and counts the play. Returns true if the sound was played.
    fn play(&self, id: u32, con: &mut DbCon, output: &dyn AudioOutput) -> bool {
        if !self.admit(id, Instant::now()) {
            return false;
        }
        let Some(file) = self.load_audio(id, con) else { return false };
        if !self.play_audio(id, file, output) {
            return false;
        }
        self.increment_play_count(id, con);
        true
    }

    /// Handles one queue message: the payload is the sound id as decimal text.
    /// Returns true if a sound was played.
    fn handle_message(&self, payload: &[u8], pool: &Pool<ConnectionManager<SqliteConnection>>, output: &dyn AudioOutput) -> bool {
        let Ok(payload_str) = std::str::from_utf8(payload) else {
            error!("queue message is not valid UTF-8");
            return false;
        };
        debug!("Payload: {}", &payload_str);

        let Ok(id) = payload_str.trim().parse::<u32>() else {
            error!("queue message is not a sound id: {:?}", payload_str);
            return false;
        };
        match pool.get() {
            Ok(mut con) => self.play(id, &mut con, output),
            Err(e) => {
                error!("no database connection: {}", e);
                false
            }
        }
    }

    /// Plays queued sounds on the default audio device.
    pub fn poll_queue(&self) {
        // the output stream is not Send, so it is created on the player thread
        match RodioOutput::try_default() {
            Ok(output) => self.poll_queue_with(&output),
            Err(e) => {
                self.control.player_has_no_device();
                error!("no audio output device, audio player stopped: {}", e);
            }
        }
    }

    /// Subscribes to the queue topic and plays every received sound id on `output`.
    pub fn poll_queue_with(&self, output: &dyn AudioOutput) {
        // wait for mqtt queue
        thread::sleep(Duration::from_millis(50));

        let mut mqttoptions = MqttOptions::new(
            &self.queue_client_id, &self.queue_ip, self.queue_port);
        mqttoptions.set_keep_alive(Duration::from_secs(self.queue_keepalive));
        if let Some((user, password)) = &self.queue_credentials {
            mqttoptions.set_credentials(user, password);
        }

        let (client, mut connection) = Client::new(mqttoptions, 10);

        let manager = ConnectionManager::<SqliteConnection>::new(&self.db_url);
        let pool = Pool::builder()
            .connection_customizer(Box::new(crate::db::SqliteCustomizer))
            .build(manager)
            .expect("Failed to create the pool.");

        // Iterate to poll the event loop for connection progress
        self.control.player_ready();
        let mut connected = false;
        for notification in connection.iter() {
            debug!("Notification = {:?}", &notification);
            match notification {
                // (re)subscribe on every new connection: the broker forgets the
                // subscription when the connection is lost
                Ok(Event::Incoming(Incoming::ConnAck(_))) => {
                    connected = true;
                    info!("audio player connected to the queue");
                    if let Err(e) = client.try_subscribe(&self.queue_topic, QoS::AtMostOnce) {
                        error!("could not subscribe to {}: {}", self.queue_topic, e);
                    }
                }
                Ok(Event::Incoming(Incoming::Publish(p))) => {
                    self.handle_message(&p.payload, &pool, output);
                }
                Ok(_) => {}
                Err(e) => {
                    if connected {
                        warn!("audio player lost the queue connection: {}", e);
                        connected = false;
                    }
                    // the next iteration reconnects; do not spin while the broker is away
                    thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! Everything except the actual sound output: `play_audio`/`poll_queue` need an
    //! audio device (`OutputStream::try_default().unwrap()`) and are not tested here.
    use super::*;
    use crate::test_util::{write_wav, TestDb};
    use rodio::Source;

    fn player(db: &TestDb) -> (AudioPlayer, Pool<ConnectionManager<SqliteConnection>>) {
        let p = AudioPlayer {
            db_url: db.uri.clone(),
            sound_dir: db.dir.path().join("sounds"),
            ..AudioPlayer::default()
        };
        let pool = Pool::builder().max_size(1)
            .build(ConnectionManager::<SqliteConnection>::new(&db.uri)).unwrap();
        (p, pool)
    }

    fn play_count(db: &TestDb, sound_id: i32) -> i32 {
        use crate::db::schema::sound::dsl::*;
        sound.filter(id.eq(sound_id)).select(play_count).first(&mut db.conn()).unwrap()
    }

    #[test]
    fn default_values() {
        let p = AudioPlayer::default();
        assert_eq!(p.queue_ip, "127.0.0.1");
        assert_eq!(p.queue_port, 1883);
        assert_eq!(p.queue_keepalive, 10);
    }

    #[test]
    fn increment_play_count_increments_only_that_sound() {
        let db = TestDb::new();
        db.seed(2);
        let (p, pool) = player(&db);
        let mut con = pool.get().unwrap();
        p.increment_play_count(1, &mut con);
        p.increment_play_count(1, &mut con);
        drop(con);
        assert_eq!(play_count(&db, 1), 2);
        assert_eq!(play_count(&db, 2), 0);
    }

    #[test]
    fn increment_play_count_for_unknown_id_is_harmless() {
        let db = TestDb::new();
        db.seed(1);
        let (p, pool) = player(&db);
        p.increment_play_count(999, &mut pool.get().unwrap());
        assert_eq!(play_count(&db, 1), 0);
    }

    #[test]
    fn load_audio_opens_file_of_sound() {
        let db = TestDb::new();
        db.seed(1); // path cat/sound_01.wav
        let (p, pool) = player(&db);
        write_wav(&p.sound_dir.join("cat/sound_01.wav"), 0.25, 8000);
        let file = p.load_audio(1, &mut pool.get().unwrap()).expect("file");

        // the file returned is what the player would hand to rodio
        let decoder = rodio::Decoder::new(BufReader::new(file)).expect("decodable WAV");
        assert_eq!(decoder.sample_rate().get(), 8000);
        assert_eq!(decoder.channels().get(), 1);
        let secs = decoder.total_duration().map(|d| d.as_secs_f32()).unwrap_or(0.0);
        assert!((secs - 0.25).abs() < 0.01, "duration {}", secs);
    }

    #[test]
    fn load_audio_unknown_id_returns_none() {
        let db = TestDb::new();
        db.seed(1);
        let (p, pool) = player(&db);
        assert!(p.load_audio(42, &mut pool.get().unwrap()).is_none());
    }

    #[test]
    fn load_audio_missing_file_returns_none() {
        let db = TestDb::new();
        db.seed(1); // no file written
        let (p, pool) = player(&db);
        assert!(p.load_audio(1, &mut pool.get().unwrap()).is_none());
    }

    #[test]
    fn load_audio_without_schema_returns_none() {
        let db = TestDb::unmigrated();
        let (p, pool) = player(&db);
        assert!(p.load_audio(1, &mut pool.get().unwrap()).is_none());
    }

    #[test]
    fn decoder_rejects_non_audio_file() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("x.wav");
        std::fs::write(&pth, b"definitely not audio").unwrap();
        assert!(rodio::Decoder::new(BufReader::new(File::open(pth).unwrap())).is_err());
    }
}

#[cfg(test)]
mod output_tests {
    //! Playback without audio hardware: a silent output records what would be played.
    use super::*;
    use crate::test_util::{start_broker, write_wav, TestDb};
    use rodio::Source;
    use std::sync::{mpsc, Arc, Mutex};

    /// Silent output: consumes the decoded samples and records (sample rate, channels,
    /// number of samples). Can be told to fail like a broken audio device.
    #[derive(Clone, Default)]
    struct RecordingOutput {
        played: Arc<Mutex<Vec<(u32, u16, usize)>>>,
        fail: bool,
        notify: Option<mpsc::Sender<()>>,
    }

    impl AudioOutput for RecordingOutput {
        fn play(&self, source: SoundSource) -> Result<(), String> {
            if self.fail {
                return Err("device gone".to_string());
            }
            let (rate, channels) = (source.sample_rate().get(), source.channels().get());
            let samples = source.count();
            self.played.lock().unwrap().push((rate, channels, samples));
            if let Some(n) = &self.notify {
                let _ = n.send(());
            }
            Ok(())
        }
    }

    fn setup(n: usize) -> (TestDb, AudioPlayer, Pool<ConnectionManager<SqliteConnection>>) {
        let db = TestDb::new();
        db.seed(n);
        let player = AudioPlayer {
            db_url: db.uri.clone(),
            sound_dir: db.dir.path().join("sounds"),
            ..AudioPlayer::default()
        };
        let pool = Pool::builder().max_size(2)
            .build(ConnectionManager::<SqliteConnection>::new(&db.uri)).unwrap();
        (db, player, pool)
    }

    fn play_count(db: &TestDb, sound_id: i32) -> i32 {
        use crate::db::schema::sound::dsl::*;
        sound.filter(id.eq(sound_id)).select(play_count).first(&mut db.conn()).unwrap()
    }

    #[test]
    fn play_hands_decoded_sound_to_output_and_counts() {
        let (db, p, pool) = setup(2);
        write_wav(&p.sound_dir.join("cat/sound_02.wav"), 0.5, 8000);
        let out = RecordingOutput::default();

        assert!(p.play(2, &mut pool.get().unwrap(), &out));
        assert_eq!(*out.played.lock().unwrap(), vec![(8000, 1, 4000)], "0.5 s mono at 8 kHz");
        assert_eq!(play_count(&db, 2), 1);
        assert_eq!(play_count(&db, 1), 0);

        assert!(p.play(2, &mut pool.get().unwrap(), &out));
        assert_eq!(play_count(&db, 2), 2);
    }

    #[test]
    fn broken_file_does_not_panic_and_is_not_counted() {
        let (db, p, pool) = setup(1);
        std::fs::create_dir_all(p.sound_dir.join("cat")).unwrap();
        std::fs::write(p.sound_dir.join("cat/sound_01.wav"), b"RIFF garbage").unwrap();
        let out = RecordingOutput::default();

        assert!(!p.play(1, &mut pool.get().unwrap(), &out));
        assert!(out.played.lock().unwrap().is_empty());
        assert_eq!(play_count(&db, 1), 0);
    }

    #[test]
    fn missing_file_or_unknown_id_is_not_played() {
        let (db, p, pool) = setup(1); // no file on disk
        let out = RecordingOutput::default();
        assert!(!p.play(1, &mut pool.get().unwrap(), &out));
        assert!(!p.play(99, &mut pool.get().unwrap(), &out));
        assert!(out.played.lock().unwrap().is_empty());
        assert_eq!(play_count(&db, 1), 0);
    }

    #[test]
    fn output_error_does_not_panic_and_is_not_counted() {
        let (db, p, pool) = setup(1);
        write_wav(&p.sound_dir.join("cat/sound_01.wav"), 0.1, 8000);
        let out = RecordingOutput { fail: true, ..Default::default() };
        assert!(!p.play(1, &mut pool.get().unwrap(), &out));
        assert_eq!(play_count(&db, 1), 0);
    }

    #[test]
    fn handle_message_parses_sound_id() {
        let (db, p, pool) = setup(1);
        write_wav(&p.sound_dir.join("cat/sound_01.wav"), 0.1, 8000);
        let out = RecordingOutput::default();

        assert!(p.handle_message(b"1", &pool, &out));
        assert!(p.handle_message(b" 1\n", &pool, &out), "surrounding whitespace is ignored");
        for bad in [&b""[..], b"abc", b"-1", b"1.5", b"\xff\xfe"] {
            assert!(!p.handle_message(bad, &pool, &out), "{:?}", bad);
        }
        assert_eq!(out.played.lock().unwrap().len(), 2);
        assert_eq!(play_count(&db, 1), 2);
    }

    /// Full queue path: MQTT message on the topic -> poll_queue_with -> output -> play count.
    #[test]
    fn poll_queue_plays_sounds_received_via_mqtt() {
        let (db, mut p, _pool) = setup(3);
        write_wav(&p.sound_dir.join("cat/sound_03.wav"), 0.25, 8000);
        let port = start_broker(db.dir.path());
        p.queue_port = port;
        p.queue_topic = "test/player".to_string();
        p.queue_client_id = "test-player".to_string();

        let (tx, rx) = mpsc::channel();
        let out = RecordingOutput { notify: Some(tx), ..Default::default() };
        let played = out.played.clone();
        std::thread::spawn(move || p.poll_queue_with(&out));

        // publish until the player is subscribed and has played the sound
        let mut opts = MqttOptions::new("test-api", "127.0.0.1", port);
        opts.set_keep_alive(Duration::from_secs(5));
        let (client, mut conn) = Client::new(opts, 10);
        std::thread::spawn(move || for _ in conn.iter() {});
        let mut ok = false;
        for _ in 0..50 {
            client.publish("test/player", QoS::AtLeastOnce, false, "3").unwrap();
            if rx.recv_timeout(Duration::from_millis(200)).is_ok() {
                ok = true;
                break;
            }
        }
        assert!(ok, "player did not play the queued sound");
        assert_eq!(played.lock().unwrap()[0], (8000, 1, 2000));
        // play count is written right after the output call
        for _ in 0..50 {
            if play_count(&db, 3) >= 1 { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(play_count(&db, 3) >= 1);
        assert_eq!(play_count(&db, 1), 0);
    }
    /// Output that keeps the sounds, like a device that is still playing them.
    #[derive(Default)]
    struct HoldingOutput {
        held: Mutex<Vec<SoundSource>>,
    }

    impl AudioOutput for HoldingOutput {
        fn play(&self, source: SoundSource) -> Result<(), String> {
            self.held.lock().unwrap().push(source);
            Ok(())
        }
    }

    #[test]
    fn paused_player_drops_messages_and_stops_playing_sounds() {
        let (db, p, pool) = setup(1);
        write_wav(&p.sound_dir.join("cat/sound_01.wav"), 0.5, 8000);
        let out = HoldingOutput::default();

        assert!(p.handle_message(b"1", &pool, &out));
        assert_eq!(p.control.playing(), 1);
        assert!(out.held.lock().unwrap()[0].next().is_some(), "sound is playing");

        p.control.pause();
        assert!(out.held.lock().unwrap()[0].next().is_none(), "pause ends the playing sound");
        assert!(!p.handle_message(b"1", &pool, &out), "queue messages are ignored while paused");
        assert_eq!(play_count(&db, 1), 1);

        out.held.lock().unwrap().clear();
        assert_eq!(p.control.playing(), 0, "finished sounds are no longer counted");
        p.control.resume();
        assert!(p.handle_message(b"1", &pool, &out));
        assert!(out.held.lock().unwrap()[0].next().is_some());
    }

    #[test]
    fn only_a_few_sounds_play_at_the_same_time() {
        let (db, mut p, pool) = setup(1);
        p.max_concurrent = 2;
        write_wav(&p.sound_dir.join("cat/sound_01.wav"), 0.5, 8000);
        let out = HoldingOutput::default();

        assert!(p.handle_message(b"1", &pool, &out));
        assert!(p.handle_message(b"1", &pool, &out));
        assert!(!p.handle_message(b"1", &pool, &out), "third sound while two are playing");
        assert_eq!(play_count(&db, 1), 2);
        out.held.lock().unwrap().pop(); // one sound ends
        assert!(p.handle_message(b"1", &pool, &out));
    }

    #[test]
    fn sound_starts_per_second_are_limited() {
        let (_db, mut p, _pool) = setup(1);
        p.max_per_second = 2; // burst 4
        let now = Instant::now();
        let admitted = (0..10).filter(|_| p.admit(1, now)).count();
        assert_eq!(admitted, 4);
        assert!(!p.admit(1, now + Duration::from_millis(100)));
        assert!(p.admit(1, now + Duration::from_millis(600)), "tokens come back with time");
        p.max_per_second = 0;
        assert!((0..100).all(|_| p.admit(1, now)), "0 = no limit");
    }
}
