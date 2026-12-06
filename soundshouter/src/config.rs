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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) limits: Option<Limits>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) player: Option<Player>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) party: Option<Party>,
}

/// Party mode: guests request songs by nickname and vote, a music service plays them.
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct Party {
    #[serde(default)]
    pub(crate) enabled: bool,
    /// "spotify" (Spotify Soloist, needs Premium), "cider" (Apple Music via Cider,
    /// experimental, x86 desktop only) or "demo" (no music service, nothing is played)
    #[serde(default = "Party::default_provider")]
    pub(crate) provider: String,
    /// open requests per nickname (0 = no limit)
    #[serde(default = "Party::default_max_open")]
    pub(crate) max_open_per_nick: u32,
    /// minimum time between two requests or votes of one client in milliseconds
    #[serde(default = "Party::default_request_interval_ms")]
    pub(crate) request_interval_ms: u64,
    /// minimum time between two searches of one client in milliseconds
    #[serde(default = "Party::default_search_interval_ms")]
    pub(crate) search_interval_ms: u64,
    /// music volume in percent of the normal volume while a sound plays (100 = no ducking)
    #[serde(default = "Party::default_duck_percent")]
    pub(crate) duck_percent: u8,
    /// downvotes that vote a song out of the queue, or a playing song off after
    /// two minutes (0 = no voting out); admins can change it in the web app
    #[serde(default = "Party::default_downvotes")]
    pub(crate) downvote_threshold: u32,
    /// without requests and fallback playlist the service may play similar songs by
    /// itself (Spotify autoplay); false = silence after the last request
    #[serde(default = "Party::default_true")]
    pub(crate) autoplay: bool,
    /// played when nobody has requested anything (e.g. "spotify:playlist:..."); empty = silence
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) fallback_playlist: Option<String>,
    /// address of the Spotify Soloist WebSocket API (`soloist --ws 127.0.0.1:9090`)
    #[serde(default = "Party::default_soloist_ws")]
    pub(crate) soloist_ws: String,
    /// soundshouter starts and watches Soloist itself (false: Soloist runs on its own)
    #[serde(default = "Party::default_true")]
    pub(crate) soloist_start: bool,
    /// the Soloist program: a path, or a name searched in PATH
    #[serde(default = "Party::default_soloist_bin")]
    pub(crate) soloist_bin: String,
    /// name of the Spotify Connect device
    #[serde(default = "Party::default_soloist_device")]
    pub(crate) soloist_device: String,
    /// base folder for Soloist's data (XDG_DATA_HOME of the process); default: Soloist's own
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) soloist_data_dir: Option<PathBuf>,
    /// redirect URI registered in the Spotify developer app (for "save as playlist");
    /// must be http://127.0.0.1:<port>/... or https
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) spotify_redirect_uri: Option<String>,
    /// address of Cider's local API
    #[serde(default = "Party::default_cider_url")]
    pub(crate) cider_url: String,
    /// Apple Music storefront (country) used for the search
    #[serde(default = "Party::default_cider_storefront")]
    pub(crate) cider_storefront: String,
    /// file with the key that encrypts the stored credentials (created if missing);
    /// default: party.key in the configuration folder
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) key_file: Option<PathBuf>,
}

impl Party {
    fn default_provider() -> String { "spotify".to_string() }
    fn default_max_open() -> u32 { 3 }
    fn default_request_interval_ms() -> u64 { 2000 }
    fn default_search_interval_ms() -> u64 { 300 }
    fn default_duck_percent() -> u8 { 35 }
    fn default_soloist_ws() -> String { "ws://127.0.0.1:9090".to_string() }
    fn default_true() -> bool { true }
    fn default_downvotes() -> u32 { 3 }
    fn default_soloist_bin() -> String { "soloist".to_string() }
    fn default_soloist_device() -> String { "Soundshouter".to_string() }
    fn default_cider_url() -> String { "http://127.0.0.1:10767".to_string() }
    fn default_cider_storefront() -> String { "de".to_string() }
}

impl Default for Party {
    fn default() -> Self {
        toml::from_str("").expect("defaults")
    }
}

/// Abuse protection of the HTTP API (all per client address).
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct Limits {
    /// minimum time between two plays of one client in milliseconds (0 = no limit)
    #[serde(default = "Limits::default_play_interval_ms")]
    pub(crate) play_interval_ms: u64,
    /// minimum time between two uploads of one client in seconds (0 = no limit)
    #[serde(default = "Limits::default_upload_interval_secs")]
    pub(crate) upload_interval_secs: u64,
    /// uploads that may wait for approval at the same time (0 = no limit)
    #[serde(default = "Limits::default_max_pending_uploads")]
    pub(crate) max_pending_uploads: u32,
    /// wrong admin secrets after which a client is locked out (0 = no limit)
    #[serde(default = "Limits::default_admin_max_failures")]
    pub(crate) admin_max_failures: u32,
    /// how long a client is locked out after too many wrong admin secrets
    #[serde(default = "Limits::default_admin_lock_secs")]
    pub(crate) admin_lock_secs: u64,
}

impl Limits {
    fn default_play_interval_ms() -> u64 { 150 }
    fn default_upload_interval_secs() -> u64 { 5 }
    fn default_max_pending_uploads() -> u32 { 50 }
    fn default_admin_max_failures() -> u32 { 5 }
    fn default_admin_lock_secs() -> u64 { 60 }
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            play_interval_ms: Self::default_play_interval_ms(),
            upload_interval_secs: Self::default_upload_interval_secs(),
            max_pending_uploads: Self::default_max_pending_uploads(),
            admin_max_failures: Self::default_admin_max_failures(),
            admin_lock_secs: Self::default_admin_lock_secs(),
        }
    }
}

/// Limits of the audio player. They apply to every queue message, also to sounds that
/// are sent straight to the MQTT broker (hardware buttons), not only to the HTTP API.
#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct Player {
    /// sounds that may play at the same time; further ones are dropped (0 = no limit)
    #[serde(default = "Player::default_max_concurrent")]
    pub(crate) max_concurrent: usize,
    /// sounds started per second, with a burst of twice that (0 = no limit)
    #[serde(default = "Player::default_max_per_second")]
    pub(crate) max_per_second: u32,
}

impl Player {
    fn default_max_concurrent() -> usize { 8 }
    fn default_max_per_second() -> u32 { 5 }
}

impl Default for Player {
    fn default() -> Self {
        Player { max_concurrent: Self::default_max_concurrent(), max_per_second: Self::default_max_per_second() }
    }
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

    /// The party settings, if party mode is enabled.
    pub(crate) fn party(&self) -> Option<Party> {
        self.party.clone().filter(|p| p.enabled)
    }

    pub(crate) fn limits(&self) -> Limits {
        self.limits.clone().unwrap_or_default()
    }

    pub(crate) fn player(&self) -> Player {
        self.player.clone().unwrap_or_default()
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

/// Where the HTTP API listens. Everything is optional: without it Rocket's own
/// configuration applies (Rocket.toml, `ROCKET_ADDRESS`, `ROCKET_PORT`).
#[derive(Deserialize, Serialize, Debug, Default, Clone)]
pub struct Api {
    /// kept so configs of older versions still load; not used
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) address: Option<IpAddr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) port: Option<u16>,
    /// Header a reverse proxy puts the real client address in (e.g. "X-Real-IP").
    /// Only set this behind a proxy: without one, clients could fake their address
    /// and so get around the rate limits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) ip_header: Option<String>,
}

#[derive(Deserialize, Serialize, Debug)]
pub struct Queue {
    pub(crate) active: bool,
    pub(crate) ip: IpAddr,
    pub(crate) port: u16,
    pub(crate) topic: String,
    /// credentials of the server's own queue clients, if the broker asks for them
    /// (`[v4.1.connections.auth]` in rumqttd.toml)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) username: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) password: Option<String>,
}

impl Queue {
    /// user name and password, if both are set
    pub(crate) fn credentials(&self) -> Option<(String, String)> {
        match (&self.username, &self.password) {
            (Some(u), Some(p)) if !u.is_empty() => Some((u.clone(), p.clone())),
            _ => None,
        }
    }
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
            username: None,
            password: None,
        },
        admin: None,
        upload: None,
        treff: None,
        leaderboard: None,
        limits: None,
        player: None,
        party: None,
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

# Where the web app and API listen (default: 127.0.0.1:8000, or what Rocket.toml and
# ROCKET_ADDRESS / ROCKET_PORT say). Use 0.0.0.0 to reach it from the network.
# ip_header: only behind a reverse proxy, the header with the real client address.
# [api]
# address = "0.0.0.0"
# port = 8000
# ip_header = "X-Real-IP"

# Abuse protection per client address (defaults shown, 0 = no limit).
# [limits]
# play_interval_ms = 150
# upload_interval_secs = 5
# max_pending_uploads = 50
# admin_max_failures = 5
# admin_lock_secs = 60

# Limits of the audio player. They also apply to sounds that reach the MQTT broker
# directly, e.g. from hardware buttons (defaults shown, 0 = no limit).
# [player]
# max_concurrent = 8
# max_per_second = 5

# The MQTT broker (rumqttd.toml) is open to the network so that hardware buttons can
# publish sound ids to the queue topic. To ask for a login, add users to rumqttd.toml:
#   [v4.1.connections.auth]
#   soundshouter = "a-long-password"
#   button1 = "another-password"
# and give the server's own clients one of them, under [queue] above:
#   username = "soundshouter"
#   password = "a-long-password"

# Party mode: guests request songs by nickname and vote, a music service plays them
# (see README, "Party-Modus"). provider: "spotify" (Spotify Soloist, needs Premium),
# "cider" (Apple Music via Cider, experimental, x86 desktop only) or "demo" (try it
# out, nothing is played). Credentials are entered in the web app (Admin > Party) and
# stored encrypted with the key in party.key next to this file.
# [party]
# enabled = true
# provider = "spotify"
# max_open_per_nick = 3
# duck_percent = 35
# fallback_playlist = "spotify:playlist:..."
# soloist_ws = "ws://127.0.0.1:9090"
# soloist_start = true          # soundshouter starts Soloist itself
# soloist_bin = "soloist"       # path or name in PATH
# soloist_device = "Soundshouter"
# spotify_redirect_uri = "http://127.0.0.1:8000/api/v1/party/spotify/callback"
# cider_url = "http://127.0.0.1:10767"
# cider_storefront = "de"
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

# To ask MQTT clients (hardware buttons, ...) for a login, list users here and set
# username/password under [queue] in config.toml for the server's own clients:
# [v4.1.connections.auth]
# soundshouter = "a-long-password"

# metrics console of the broker, only reachable from this machine
[console]
listen = "127.0.0.1:3030"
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
    toml::from_str(&cnf_string).map_err(|e| io::Error::new(
        io::ErrorKind::InvalidData, format!("{}: {}", pth.display(), e)))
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
        assert!(c.api.is_some(), "old [api] active = ... still loads");
        assert!(!c.queue.active);
        assert!(c.queue.ip.is_ipv6());
        assert_eq!(c.queue.port, 11883);
    }

    #[test]
    fn broken_config_is_an_error_that_names_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        fs::write(&pth, "[general\nsound_file_path = 3").unwrap();
        let err = load_config(&pth).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("config.toml"), "{err}");
    }

    #[test]
    fn api_limits_player_and_queue_login_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let pth = dir.path().join("config.toml");
        let base = "[general]\nsound_file_path = \"/s/sounds\"\ndb_uri = \"/d\"\n\n[queue]\nactive = true\nip = \"127.0.0.1\"\nport = 1883\ntopic = \"t\"\n";
        fs::write(&pth, base).unwrap();
        let c = load_config(&pth).unwrap();
        assert_eq!(c.limits().play_interval_ms, 150);
        assert_eq!(c.limits().max_pending_uploads, 50);
        assert_eq!(c.player().max_concurrent, 8);
        assert_eq!(c.queue.credentials(), None);

        fs::write(&pth, format!("{base}username = \"srv\"\npassword = \"pw\"\n\n[api]\naddress = \"0.0.0.0\"\nport = 9000\nip_header = \"X-Real-IP\"\n\n[limits]\nplay_interval_ms = 0\n\n[player]\nmax_concurrent = 2\n")).unwrap();
        let c = load_config(&pth).unwrap();
        let api = c.api.clone().unwrap();
        assert_eq!(api.address.unwrap().to_string(), "0.0.0.0");
        assert_eq!(api.port, Some(9000));
        assert_eq!(api.ip_header.as_deref(), Some("X-Real-IP"));
        assert_eq!(c.limits().play_interval_ms, 0);
        assert_eq!(c.limits().upload_interval_secs, 5, "missing value keeps its default");
        assert_eq!(c.player().max_concurrent, 2);
        assert_eq!(c.player().max_per_second, 5);
        assert_eq!(c.queue.credentials(), Some(("srv".to_string(), "pw".to_string())));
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
