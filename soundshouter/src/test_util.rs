//! Shared helpers for the unit and integration tests (only compiled with `cargo test`).

use std::fs::{self, File};
use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};

use diesel::SqliteConnection;
use tempfile::TempDir;

use crate::config::{Config, General, Queue};
use crate::db::{establish_connection, get_or_create_category, get_or_create_sound, get_or_create_subcategory, run_migration};

/// A migrated SQLite database in its own temporary directory.
/// The directory (and the database) is removed when the value is dropped.
pub struct TestDb {
    pub dir: TempDir,
    pub uri: String,
}

impl TestDb {
    pub fn new() -> Self {
        let db = Self::unmigrated();
        run_migration(&mut db.conn());
        db
    }

    /// Database file without any tables (to provoke DB errors).
    pub fn unmigrated() -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let uri = dir.path().join("test.sqlite3").to_str().unwrap().to_string();
        TestDb { dir, uri }
    }

    pub fn conn(&self) -> SqliteConnection {
        establish_connection(Some(&self.uri))
    }

    /// Seeds two categories, one subcategory each and `n_sounds` sounds.
    /// Sounds alternate between the categories; every third sound has a subcategory.
    /// Sound `i` (1-based) is named `sound_{i:02}` with path `cat/sound_{i:02}.wav`
    /// and duration `i` seconds, so its database id is `i`.
    pub fn seed(&self, n_sounds: usize) -> Seeded {
        let c = &mut self.conn();
        let movies = get_or_create_category(c, "Movies").unwrap();
        let games = get_or_create_category(c, "Games").unwrap();
        let starwars = get_or_create_subcategory(c, "StarWars", movies.id).unwrap();
        let doom = get_or_create_subcategory(c, "Doom", games.id).unwrap();

        for i in 1..=n_sounds {
            let (cat, sub) = if i % 2 == 1 { (movies.id, starwars.id) } else { (games.id, doom.id) };
            let sub = if i % 3 == 0 { Some(sub) } else { None };
            let name = format!("sound_{:02}", i);
            get_or_create_sound(c, &name, &format!("cat/{}.wav", name), i as f32, Some(cat), sub).unwrap();
        }
        Seeded { movies: movies.id, games: games.id, starwars: starwars.id, doom: doom.id }
    }
}

pub struct Seeded {
    pub movies: i32,
    pub games: i32,
    pub starwars: i32,
    pub doom: i32,
}

/// Writes a mono 16 bit PCM WAV file (a quiet 440 Hz sine) of the given length.
pub fn write_wav(path: &Path, seconds: f32, sample_rate: u32) {
    let n = (seconds * sample_rate as f32) as u32;
    let data_len = n * 2;
    let mut buf: Vec<u8> = Vec::with_capacity(44 + data_len as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_len).to_le_bytes());
    buf.extend_from_slice(b"WAVEfmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..n {
        let t = i as f32 / sample_rate as f32;
        let s = ((t * 440.0 * std::f32::consts::TAU).sin() * 3000.0) as i16;
        buf.extend_from_slice(&s.to_le_bytes());
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    File::create(path).unwrap().write_all(&buf).unwrap();
}

/// Returns a TCP port that was free a moment ago.
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

pub const TEST_ADMIN_SECRET: &str = "test-secret-1337";

/// Application config pointing at the given database / MQTT port.
pub fn test_config(db_uri: &str, sound_dir: PathBuf, mqtt_port: u16, topic: &str) -> Config {
    Config {
        general: General { sound_file_path: sound_dir, db_uri: db_uri.to_string() },
        api: None,
        queue: Queue {
            active: true,
            ip: IpAddr::V4(Ipv4Addr::LOCALHOST),
            port: mqtt_port,
            topic: topic.to_string(),
            username: None,
            password: None,
        },
        admin: Some(crate::config::Admin { secret: TEST_ADMIN_SECRET.to_string() }),
        upload: None,
        treff: None,
        leaderboard: None,
        // most tests send many requests from one address; the limits have their own tests
        limits: Some(crate::config::Limits { play_interval_ms: 0, upload_interval_secs: 0, ..Default::default() }),
        player: None,
        party: None,
    }
}

/// Starts the embedded broker (same code path as `soundshouter serve`) on a free
/// local port, using the router settings of the default broker config.
/// Returns the port once the broker accepts TCP connections.
pub fn start_broker(dir: &Path) -> u16 {
    let port = free_port();
    let conf = dir.join("rumqttd.toml");
    fs::write(&conf, format!(r#"id = 0
[router]
id = 0
max_connections = 100
max_outgoing_packet_count = 200
max_segment_size = 104857600
max_segment_count = 10

[v4.1]
name = "v4-1"
listen = "127.0.0.1:{port}"
next_connection_delay_ms = 1

[v4.1.connections]
connection_timeout_ms = 60000
max_payload_size = 20480
max_inflight_count = 100
dynamic_filters = true
"#)).unwrap();

    let conf = conf.to_str().unwrap().to_string();
    std::thread::spawn(move || { let _ = crate::broker::run_broker(conf); });

    for _ in 0..100 {
        if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
            return port;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("broker did not start on port {}", port);
}
