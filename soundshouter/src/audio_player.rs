use diesel::r2d2::{ConnectionManager, Pool, PooledConnection};
use diesel::{ExpressionMethods, QueryDsl, SqliteConnection};
use diesel::prelude::*;
use rodio;
use rumqttc::{Client, Event, Incoming, MqttOptions, QoS};
use std::fs::File;
use std::io::BufReader;
use std::time::Duration;
use std::{thread};
use std::path::PathBuf;
use log::{debug, error};
use crate::db::models::{PSound};
pub struct AudioPlayer {
    pub(crate) db_url: String,
    pub(crate) sound_dir: PathBuf,
    pub(crate) queue_client_id: String,
    pub(crate) queue_ip: String,
    pub(crate) queue_port: u16,
    pub(crate) queue_topic: String,
    pub(crate) queue_keepalive: u64,
}

use rodio::OutputStreamHandle;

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
        }
    }
}

impl AudioPlayer {
    fn increment_play_count(&self, sound_id: u32, con: &mut PooledConnection<ConnectionManager<SqliteConnection>>) {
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

    fn load_audio(&self, sound_id: u32, con: &mut PooledConnection<ConnectionManager<SqliteConnection>>) -> Option<File> {
        use crate::db::schema::sound;

        let snd_lst: Vec<PSound> = if let Ok(snd) = sound::dsl::sound
            .filter(sound::dsl::id.eq(sound_id as i32))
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

    fn play_audio(&self, file: File, stream_handle: &OutputStreamHandle) {
        let sink = rodio::Sink::try_new(&stream_handle).unwrap();
        sink.append(rodio::Decoder::new(BufReader::new(file)).unwrap());
        sink.detach();
    }

    fn play(&self, id: u32, con: &mut PooledConnection<ConnectionManager<SqliteConnection>>, stream_handle: &OutputStreamHandle) {
        let pth = self.load_audio(id, con);
        // increment play count
        // submit_to_play_queue(id);
        match pth {
            Some(file) => {
                self.play_audio(file, stream_handle);
                self.increment_play_count(id, con);
            },
            None => {}
        };
    }

    pub fn poll_queue(&self) {
        // wait for mqtt queue
        thread::sleep(Duration::from_millis(50));

        let mut mqttoptions = MqttOptions::new(
            &self.queue_client_id, &self.queue_ip, self.queue_port);
        mqttoptions.set_keep_alive(Duration::from_secs(self.queue_keepalive));

        let (client, mut connection) = Client::new(mqttoptions, 10);
        client
            .subscribe(&self.queue_topic, QoS::AtMostOnce)
            .unwrap();

        let manager = ConnectionManager::<SqliteConnection>::new(&self.db_url);
        let pool = Pool::builder()
            .build(manager)
            .expect("Failed to create the pool.");

        let (_stream, stream_handle) = rodio::OutputStream::try_default().unwrap();

        // Iterate to poll the event loop for connection progress
        let mut con_iter = connection.iter();
        let mut i = 0;
        loop {
            i = if i < usize::MAX { i + 1 } else { 1 };

            let notification = con_iter.next()
                .expect("audio player connection error");

            debug!("Notification = {:?}", &notification);
            match notification {
                Ok(Event::Incoming(Incoming::Publish(p))) => {
                    let payload_str = std::str::from_utf8(&p.payload).unwrap();
                    debug!("Payload: {}", &payload_str);

                    if let Ok(id) = payload_str.parse::<u32>() {
                        match pool.get() {
                            Ok(mut con) => {
                                self.play(id, &mut con, &stream_handle);
                            },
                            Err(_e) => {}
                        };
                    };
                }
                Ok(_) => {}
                Err(_e) => {
                    // error!("Error: {:?}", &e);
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
        assert_eq!(decoder.sample_rate(), 8000);
        assert_eq!(decoder.channels(), 1);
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
