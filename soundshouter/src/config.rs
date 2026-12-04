use std::{fs, io};
use std::fs::File;
use std::io::{Read, Write};
use std::net::IpAddr;
use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use directories::ProjectDirs;

#[derive(Debug)]
/// Soundshouter base dir configuration
pub struct DirConfig {
    // pub(crate) rocket_conf: PathBuf,
    pub(crate) queue_conf: PathBuf,
    pub(crate) config_dir: PathBuf,
    pub(crate) data_dir: PathBuf,
    pub(crate) log_conf: PathBuf,
}

#[derive(Deserialize, Serialize, Debug)]
/// Soundshouter configuration
pub struct Config {
    pub(crate) general: General,
    pub(crate) api: Option<Api>,
    pub(crate) queue: Queue,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) admin: Option<Admin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) upload: Option<UploadLimits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) treff: Option<Treff>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) leaderboard: Option<Leaderboard>,
}

/// Leaderboard: highscore = jumprun_best + keller_best + shout_weight × shouts.
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct Leaderboard {
    #[serde(default = "Leaderboard::default_shout_weight")]
    pub(crate) shout_weight: u32,
    /// plausibility limit for game points: at most this many points per second played
    #[serde(default = "Leaderboard::default_max_points_per_second")]
    pub(crate) max_points_per_second: u32,
}

impl Leaderboard {
    fn default_shout_weight() -> u32 { 10 }
    fn default_max_points_per_second() -> u32 { 40 }
}

impl Default for Leaderboard {
    fn default() -> Self {
        Leaderboard { shout_weight: Self::default_shout_weight(), max_points_per_second: Self::default_max_points_per_second() }
    }
}

/// The hidden jump'n'run ("Treffpunkt") in the web app.
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct Treff {
    /// Speaker blocks in the game play a sound on the server.
    #[serde(default = "Treff::default_sounds")]
    pub(crate) sounds: bool,
    /// At most one game sound per room within this many seconds (0 = no limit).
    #[serde(default = "Treff::default_sound_cooldown_secs")]
    pub(crate) sound_cooldown_secs: u64,
}

impl Treff {
    fn default_sounds() -> bool { true }
    fn default_sound_cooldown_secs() -> u64 { 10 }
}

impl Default for Treff {
    fn default() -> Self {
        Treff { sounds: Self::default_sounds(), sound_cooldown_secs: Self::default_sound_cooldown_secs() }
    }
}

/// Admin functions (approving uploads). There is no user management, so admins
/// identify themselves with this shared secret. Empty or missing = disabled.
#[derive(Deserialize, Serialize, Debug, Default, Clone)]
pub struct Admin {
    #[serde(default)]
    pub(crate) secret: String,
}

/// Limits for sounds uploaded through the web app.
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct UploadLimits {
    #[serde(default = "UploadLimits::default_max_seconds")]
    pub(crate) max_seconds: f32,
    #[serde(default = "UploadLimits::default_max_bytes")]
    pub(crate) max_bytes: u64,
}

impl UploadLimits {
    fn default_max_seconds() -> f32 { 30.0 }
    fn default_max_bytes() -> u64 { 10 * 1024 * 1024 }
}

impl Default for UploadLimits {
    fn default() -> Self {
        UploadLimits { max_seconds: Self::default_max_seconds(), max_bytes: Self::default_max_bytes() }
    }
}

impl Config {
    /// The admin secret, if admin functions are enabled.
    pub(crate) fn admin_secret(&self) -> Option<&str> {
        self.admin.as_ref().map(|a| a.secret.trim()).filter(|s| !s.is_empty())
    }

    pub(crate) fn leaderboard(&self) -> Leaderboard {
        self.leaderboard.clone().unwrap_or_default()
    }

    pub(crate) fn treff(&self) -> Treff {
        self.treff.clone().unwrap_or_default()
    }

    pub(crate) fn upload_limits(&self) -> UploadLimits {
        self.upload.clone().unwrap_or_default()
    }

    /// Folder for uploads waiting for approval (next to the sound folder).
    pub(crate) fn upload_dir(&self) -> PathBuf {
        self.general.sound_file_path.parent()
            .map(|p| p.join("uploads"))
            .unwrap_or_else(|| PathBuf::from("uploads"))
    }
}

#[derive(Deserialize, Serialize, Debug)]
pub struct General {
    pub(crate) sound_file_path: PathBuf,
    pub(crate) db_uri: String,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct Api {
    active: bool,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct Queue {
    pub(crate) active: bool,
    pub(crate) ip: IpAddr,
    pub(crate) port: u16,
    pub(crate) topic: String,
}

#[cfg(not(target_os = "macos"))]
fn qualifier() -> &'static str { "de" }
#[cfg(target_os = "macos")]
fn qualifier() -> &'static str { "" }

/// Checks if configuration dir is available. If not available, the directory and default config
/// files will be created.
/// If directory and configurations exist, loads returns configuration.
pub fn init_app() -> Result<(DirConfig, Config), io::Error> {
    let proj_dirs = ProjectDirs::from(
        qualifier(), "Megalaessig",  "Soundshouter")
        .expect("could not find project directories");

    let config_dir = proj_dirs.config_dir().to_path_buf();
    if !config_dir.try_exists()? {
        fs::create_dir_all(proj_dirs.config_dir())?;
    }

    let data_path = proj_dirs.data_dir().to_path_buf();
    if !data_path.try_exists()? {
        fs::create_dir_all(&data_path)?;
    }

    let config_path = proj_dirs.config_dir().join("config.toml");
    let config = if config_path.exists() {
        load_config(&config_path)?
    }
    else {
        create_default_config(&config_path, &data_path)?
    };
    let queue_conf = proj_dirs.config_dir().join("rumqttd.toml");
    if !queue_conf.exists() {
        create_broker_config(&queue_conf)?;
    }
    let rocket_conf = proj_dirs.config_dir().join("Rocket.toml");
    if !rocket_conf.exists() {
        create_api_config(&rocket_conf, &config.general.db_uri)?;
    }

    let log_conf = proj_dirs.config_dir().join("log4rs.yml");
    if !log_conf.exists() {
        create_log_config(&log_conf)?;
    };
    std::env::set_var("ROCKET_CONFIG", &rocket_conf);

    Ok((DirConfig {
        // rocket_conf,
        queue_conf,
        config_dir,
        data_dir: data_path,
        log_conf
    }, config))
}

fn create_log_config(pth: &PathBuf) -> Result<(), io::Error> {
    let config = r#"
appenders:
  stdout:
    kind: console
root:
  level: warn
  appenders:
    - stdout
loggers:
  rumqttd::router::routing: { level: off }
  rumqttd::server::broker: { level: off }
  rocket: { level: info }
  soundshouter: { level: info }
"#;
    let mut file = File::create(pth)?;
    file.write_all(config.as_bytes())?;

    Ok(())
}

fn create_default_config(pth: &PathBuf, data_pth: &PathBuf) -> Result<Config, io::Error> {
    let config = Config {
        general: General {
            sound_file_path: data_pth.join("sounds"),
            db_uri: data_pth.join("soundshouter.sqlite3").to_str().unwrap().to_string(),
        },
        api: None, // Some(Api { active: true }),
        queue: Queue {
            active: true,
            ip: IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1)),
            port: 1883,
            topic: "soundshouter/queue".to_string(),
        },
        admin: None,
        upload: None,
        treff: None,
        leaderboard: None,
    };

    let mut file = File::create(pth)?;
    let toml = toml::to_string(&config).expect(
        "could not serialize config to toml");

    let commented_conf = r#"# soundshouter configuration file
#

"#.to_string() + toml.as_str() + DEFAULT_ADMIN_AND_UPLOAD;

    file.write_all(commented_conf.as_bytes())?;

    Ok(config)
}

/// Appended to a new config.toml: documented, admin disabled until a secret is set.
const DEFAULT_ADMIN_AND_UPLOAD: &str = r#"
# Admin functions (approving sounds uploaded through the web app).
# There is no user management: admins identify themselves with this secret,
# which they enter in the web app ("Admin"). Empty = admin functions disabled.
# Use a long random value, e.g. the output of `openssl rand -hex 24`.
[admin]
secret = ""

# Limits for uploaded sounds (defaults shown).
# [upload]
# max_seconds = 30
# max_bytes = 10485760

# Hidden jump'n'run in the web app: speaker blocks play a sound on the server,
# at most one per game room within sound_cooldown_secs (defaults shown).
# [treff]
# sounds = true
# sound_cooldown_secs = 10

# Leaderboard: highscore = jumprun_best + keller_best + shout_weight * shouts.
# Game points are only accepted up to max_points_per_second of playing time
# (plus 300 points, so short runs with a lucky start still count).
# [leaderboard]
# shout_weight = 10
# max_points_per_second = 40
"#;

fn create_broker_config(pth: &PathBuf) -> Result<(), io::Error> {
    let config = r#"id = 0
[router]
id = 0
max_connections = 10010
max_outgoing_packet_count = 200
max_segment_size = 104857600
max_segment_count = 10

[v4.1]
name = "v4-1"
listen = "0.0.0.0:1883"
next_connection_delay_ms = 1

[v4.1.connections]
connection_timeout_ms = 60000
max_payload_size = 20480
max_inflight_count = 100
dynamic_filters = true

[console]
listen = "0.0.0.0:3030"
"#;

    let mut file = File::create(pth)?;
    file.write_all(config.as_bytes())?;

    Ok(())
}

fn create_api_config(pth: &PathBuf, dburi: &String) -> Result<(), io::Error> {
    let config = format!(r#"[default.databases.soundshouter]
url = "{}"
timeout = 10"#, dburi);

    let mut file = File::create(pth)?;
    file.write_all(config.as_bytes())?;

    Ok(())
}

fn load_config(pth: &PathBuf) -> Result<Config, io::Error> {
    let mut file = File::open(pth)?;
    let mut cnf_string = String::new();
    file.read_to_string(&mut cnf_string)?;
    let config: Config = toml::from_str(&*cnf_string).unwrap();

    Ok(config)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_written_and_reloaded() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        let data = dir.path().join("data");
        let created = create_default_config(&pth, &data).unwrap();

        let text = fs::read_to_string(&pth).unwrap();
        assert!(text.starts_with("# soundshouter configuration file"));

        let loaded = load_config(&pth).unwrap();
        assert_eq!(loaded.general.sound_file_path, data.join("sounds"));
        assert_eq!(loaded.general.db_uri, data.join("soundshouter.sqlite3").to_str().unwrap());
        assert_eq!(loaded.general.db_uri, created.general.db_uri);
        assert!(loaded.api.is_none());
        assert!(loaded.queue.active);
        assert_eq!(loaded.queue.ip.to_string(), "127.0.0.1");
        assert_eq!(loaded.queue.port, 1883);
        // was "soudnshouter/queue" before; existing config files keep their stored value
        assert_eq!(loaded.queue.topic, "soundshouter/queue");
    }

    /// Configs created by older versions contain the misspelled topic; it is read as is,
    /// so API and player keep using the same topic after an update.
    #[test]
    fn old_config_with_misspelled_topic_still_works() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        fs::write(&pth, "[general]\nsound_file_path = \"/s\"\ndb_uri = \"/d\"\n\n[queue]\nactive = true\nip = \"127.0.0.1\"\nport = 1883\ntopic = \"soudnshouter/queue\"\n").unwrap();
        let c = load_config(&pth).unwrap();
        assert_eq!(c.queue.topic, "soudnshouter/queue");
        assert_eq!(c.admin_secret(), None, "old configs have no [admin]: admin stays disabled");
    }

    #[test]
    fn new_config_documents_admin_secret_but_leaves_it_disabled() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        create_default_config(&pth, &dir.path().join("data")).unwrap();
        let text = fs::read_to_string(&pth).unwrap();
        assert!(text.contains("[admin]\nsecret = \"\""), "{text}");
        assert!(text.contains("openssl rand -hex 24"));
        let c = load_config(&pth).unwrap();
        assert_eq!(c.admin_secret(), None);
        assert_eq!(c.upload_limits().max_seconds, 30.0);
        assert_eq!(c.upload_limits().max_bytes, 10 * 1024 * 1024);
        assert_eq!(c.upload_dir(), dir.path().join("data/uploads"));
    }

    #[test]
    fn admin_secret_and_upload_limits_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        fs::write(&pth, "[general]\nsound_file_path = \"/s/sounds\"\ndb_uri = \"/d\"\n\n[queue]\nactive = true\nip = \"127.0.0.1\"\nport = 1883\ntopic = \"t\"\n\n[admin]\nsecret = \"  geheim  \"\n\n[upload]\nmax_seconds = 12.5\n").unwrap();
        let c = load_config(&pth).unwrap();
        assert_eq!(c.admin_secret(), Some("geheim"));
        assert_eq!(c.upload_limits().max_seconds, 12.5);
        assert_eq!(c.upload_limits().max_bytes, 10 * 1024 * 1024, "missing value keeps its default");
    }

    #[test]
    fn treff_settings_have_defaults_and_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        let base = "[general]\nsound_file_path = \"/s/sounds\"\ndb_uri = \"/d\"\n\n[queue]\nactive = true\nip = \"127.0.0.1\"\nport = 1883\ntopic = \"t\"\n";
        fs::write(&pth, base).unwrap();
        let c = load_config(&pth).unwrap();
        assert!(c.treff().sounds);
        assert_eq!(c.treff().sound_cooldown_secs, 10);
        fs::write(&pth, format!("{base}\n[treff]\nsound_cooldown_secs = 30\n")).unwrap();
        let c = load_config(&pth).unwrap();
        assert!(c.treff().sounds, "missing value keeps its default");
        assert_eq!(c.treff().sound_cooldown_secs, 30);
        assert_eq!(c.leaderboard().shout_weight, 10);
        fs::write(&pth, format!("{base}\n[leaderboard]\nshout_weight = 3\n")).unwrap();
        let c = load_config(&pth).unwrap();
        assert_eq!(c.leaderboard().shout_weight, 3);
        assert_eq!(c.leaderboard().max_points_per_second, 40, "missing value keeps its default");
    }

    #[test]
    fn hand_written_config_is_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        fs::write(&pth, r#"
[general]
sound_file_path = "/srv/sounds"
db_uri = "/srv/db.sqlite3"

[api]
active = false

[queue]
active = false
ip = "::1"
port = 11883
topic = "lan/queue"
"#).unwrap();
        let c = load_config(&pth).unwrap();
        assert_eq!(c.general.sound_file_path, PathBuf::from("/srv/sounds"));
        assert!(c.api.is_some());
        assert!(!c.queue.active);
        assert!(c.queue.ip.is_ipv6());
        assert_eq!(c.queue.port, 11883);
    }

    #[test]
    fn missing_config_file_is_an_io_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load_config(&dir.path().join("nope.toml")).is_err());
    }

    #[test]
    fn rocket_config_contains_database_url() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("Rocket.toml");
        create_api_config(&pth, &"/data/x.sqlite3".to_string()).unwrap();
        let v: toml::Value = toml::from_str(&fs::read_to_string(&pth).unwrap()).unwrap();
        let db = &v["default"]["databases"]["soundshouter"];
        assert_eq!(db["url"].as_str(), Some("/data/x.sqlite3"));
        assert_eq!(db["timeout"].as_integer(), Some(10));
    }

    #[test]
    fn broker_config_is_a_valid_rumqttd_config() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("rumqttd.toml");
        create_broker_config(&pth).unwrap();
        // same parsing as broker::run_broker
        let conf: rumqttd::Config = config::Config::builder()
            .add_source(config::File::with_name(pth.to_str().unwrap()))
            .build().unwrap()
            .try_deserialize().unwrap();
        let v4 = conf.v4.expect("v4 listener");
        assert_eq!(v4["1"].listen.port(), 1883);
        assert!(conf.console.is_some());
    }

    #[test]
    fn log_config_is_a_valid_log4rs_config() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("log4rs.yml");
        create_log_config(&pth).unwrap();
        log4rs::config::load_config_file(&pth, Default::default()).expect("valid log4rs config");
    }
}
