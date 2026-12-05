//! Starts and watches the Spotify Soloist process, so the host does not have to run
//! it in a terminal.
//!
//! The API key from Admin > Party (stored encrypted) is handed to
//! `soloist setup-api-key` on stdin, which saves it in Soloist's data folder; Soloist
//! itself is then started without the key on its command line, so it never shows up
//! in the process list (`ps`). The process is restarted when it ends (with a growing
//! pause), and when the key changes. Exit code 10 means the build has expired (Soloist
//! builds run for 90 days).
//!
//! Soloist outlives soundshouter on purpose: it runs in its own session (setsid), so a
//! restart of soundshouter (Ctrl+C, systemd restart, update) does not interrupt the
//! music. On start, a Soloist that already answers on the WebSocket address is taken
//! over instead of starting a second one; it is restarted via its pid file.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use log::{info, warn};
use rocket::serde::Serialize;
use rocket::tokio::{self, io::AsyncBufReadExt, io::AsyncWriteExt, process::Command, sync::Notify};
use utoipa::ToSchema;

use super::secrets::{self, Secrets};

const LOG_LINES: usize = 30;
/// Exit code of an expired Soloist build.
const EXPIRED: i32 = 10;

/// What the process is doing, for Admin > Party.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq, Default)]
pub struct PlayerProcess {
    /// soundshouter starts Soloist itself
    pub managed: bool,
    /// running, starting, stopped, expired, missing, no_key
    pub state: String,
    /// German text for the admin
    pub message: String,
    /// last lines Soloist wrote
    pub log: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ProcConfig {
    pub bin: String,
    pub device_name: String,
    /// address for `--ws`, e.g. 127.0.0.1:9090
    pub ws_addr: String,
    pub data_dir: Option<PathBuf>,
}

pub struct SoloistProcess {
    conf: ProcConfig,
    secrets: Arc<Secrets>,
    state: Mutex<PlayerProcess>,
    log: Mutex<VecDeque<String>>,
    restart: Notify,
}

/// `ws://127.0.0.1:9090/...` → `127.0.0.1:9090`
pub fn ws_addr(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    rest.split('/').next().unwrap_or(rest).to_string()
}

/// The binary: an absolute/relative path as given, else searched in PATH.
pub fn find_bin(bin: &str) -> Option<PathBuf> {
    let p = PathBuf::from(bin);
    if bin.contains('/') { return p.is_file().then_some(p); }
    std::env::var_os("PATH").and_then(|paths| std::env::split_paths(&paths).map(|d| d.join(bin)).find(|c| c.is_file()))
}

impl SoloistProcess {
    pub fn new(conf: ProcConfig, secrets: Arc<Secrets>) -> Arc<Self> {
        Arc::new(SoloistProcess {
            conf, secrets,
            state: Mutex::new(PlayerProcess { managed: true, state: "starting".into(), message: "Soloist wird gestartet …".into(), log: vec![] }),
            log: Mutex::new(VecDeque::new()),
            restart: Notify::new(),
        })
    }

    pub fn info(&self) -> PlayerProcess {
        let mut s = self.state.lock().unwrap().clone();
        s.log = self.log.lock().unwrap().iter().cloned().collect();
        s
    }

    /// Restarts Soloist (e.g. after a new API key).
    pub fn restart(&self) { self.restart.notify_one(); }

    fn set(&self, state: &str, message: impl Into<String>) {
        let mut s = self.state.lock().unwrap();
        s.state = state.into();
        s.message = message.into();
    }

    fn push_log(&self, line: String) {
        let mut l = self.log.lock().unwrap();
        if l.len() >= LOG_LINES { l.pop_front(); }
        l.push_back(line);
    }

    fn command(&self, bin: &PathBuf) -> Command {
        let mut c = Command::new(bin);
        if let Some(d) = &self.conf.data_dir { c.env("XDG_DATA_HOME", d); }
        #[cfg(unix)]
        unsafe {
            // own session: Ctrl+C or the end of soundshouter does not stop the music
            c.pre_exec(|| { libc::setsid(); Ok(()) });
        }
        c
    }

    /// Saves the key in Soloist's data folder (`soloist setup-api-key`, key on stdin).
    async fn install_key(&self, bin: &PathBuf, key: &str) -> Result<(), String> {
        let mut c = self.command(bin);
        c.arg("setup-api-key").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(format!("{}\n", key).as_bytes()).await.map_err(|e| e.to_string())?;
        }
        let out = tokio::time::timeout(Duration::from_secs(20), child.wait_with_output()).await
            .map_err(|_| "setup-api-key antwortet nicht".to_string())?.map_err(|e| e.to_string())?;
        if out.status.success() { return Ok(()); }
        let text = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if text.is_empty() { format!("setup-api-key: {}", out.status) } else { text })
    }

    /// Soloist answers on its WebSocket address.
    async fn listening(&self) -> bool {
        tokio::time::timeout(Duration::from_secs(1), tokio::net::TcpStream::connect(&self.conf.ws_addr)).await
            .is_ok_and(|r| r.is_ok())
    }

    /// `soloist.pid` in Soloist's data folder.
    fn pid_file(&self) -> Option<PathBuf> {
        let base = self.conf.data_dir.clone()
            .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
        Some(base.join("soloist").join("soloist.pid"))
    }

    /// Ends a Soloist that soundshouter did not start in this run.
    async fn stop_adopted(&self) {
        let pid = self.pid_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| t.trim().parse::<i32>().ok());
        match pid {
            #[cfg(unix)]
            Some(pid) if pid > 1 => unsafe { libc::kill(pid, libc::SIGTERM); },
            _ => warn!("party: no pid of the running Soloist found, cannot restart it"),
        }
        for _ in 0..50 {
            if !self.listening().await { return; }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }

    async fn read_key(&self) -> Option<String> {
        let s = self.secrets.clone();
        tokio::task::spawn_blocking(move || s.get(secrets::SOLOIST_API_KEY)).await.ok().flatten()
    }

    /// Runs until the process ends.
    pub async fn run(self: Arc<Self>) {
        let Some(bin) = find_bin(&self.conf.bin) else {
            self.set("missing", format!("Soloist wurde nicht gefunden ({}). Installieren oder in config.toml unter [party] soloist_bin den Pfad eintragen.", self.conf.bin));
            warn!("party: Soloist binary {:?} not found", self.conf.bin);
            return;
        };
        let mut installed: Option<String> = None;
        let mut backoff = Duration::from_secs(2);
        loop {
            // a Soloist from before (soundshouter was restarted): keep it, the music goes on
            if self.listening().await {
                info!("party: Soloist already runs on {}, taking it over", self.conf.ws_addr);
                self.set("running", "Soloist läuft (vom letzten Start übernommen, die Musik lief weiter).");
                let restart = loop {
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(2)) => if !self.listening().await { break false },
                        _ = self.restart.notified() => break true,
                    }
                };
                if restart {
                    info!("party: restarting the Soloist that was taken over");
                    self.stop_adopted().await;
                    installed = None;
                } else {
                    warn!("party: the Soloist that was taken over has ended");
                }
                continue;
            }
            let key = self.read_key().await;
            match &key {
                None => {
                    self.set("no_key", "Trag unter Admin > Party den Soloist-API-Key ein, dann startet Soloist.");
                    self.restart.notified().await;
                    continue;
                }
                Some(k) if installed.as_deref() != Some(k) => {
                    match self.install_key(&bin, k).await {
                        Ok(()) => { installed = key.clone(); info!("party: Soloist API key installed"); }
                        Err(e) => {
                            self.set("stopped", format!("Der Soloist-API-Key wurde nicht angenommen: {}", e));
                            self.push_log(e);
                            self.restart.notified().await;
                            continue;
                        }
                    }
                }
                _ => {}
            }

            let mut c = self.command(&bin);
            c.args(["--device-name", &self.conf.device_name, "--ws", &self.conf.ws_addr])
                .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
            let started = Instant::now();
            let mut child = match c.spawn() {
                Ok(c) => c,
                Err(e) => {
                    self.set("stopped", format!("Soloist ließ sich nicht starten: {}", e));
                    tokio::select! { _ = tokio::time::sleep(Duration::from_secs(30)) => {}, _ = self.restart.notified() => {} }
                    continue;
                }
            };
            info!("party: started Soloist ({}) as \"{}\" on {}", bin.display(), self.conf.device_name, self.conf.ws_addr);
            self.set("running", "Soloist läuft.");
            for pipe in [child.stdout.take().map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>),
                         child.stderr.take().map(|p| Box::new(p) as Box<dyn tokio::io::AsyncRead + Unpin + Send>)].into_iter().flatten() {
                let me = self.clone();
                tokio::spawn(async move {
                    let mut lines = tokio::io::BufReader::new(pipe).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        log::debug!("soloist: {}", line);
                        me.push_log(line);
                    }
                });
            }

            let status = tokio::select! {
                s = child.wait() => s.ok(),
                _ = self.restart.notified() => {
                    info!("party: restarting Soloist");
                    let _ = child.kill().await;
                    backoff = Duration::from_secs(2);
                    continue;
                }
            };
            let code = status.and_then(|s| s.code());
            if code == Some(EXPIRED) {
                self.set("expired", "Dieser Soloist-Build ist abgelaufen (Builds laufen 90 Tage). Bitte eine neue Version von developer.spotify.com herunterladen.");
                warn!("party: Soloist build expired");
                self.restart.notified().await;
                continue;
            }
            // ran for a while: start again soon; ended right away: wait longer each time
            if started.elapsed() > Duration::from_secs(60) { backoff = Duration::from_secs(2); }
            self.set("stopped", format!("Soloist hat sich beendet (Code {}). Neuer Versuch in {} s. Läuft schon ein anderes Soloist auf {}?",
                                        code.map(|c| c.to_string()).unwrap_or_else(|| "?".into()), backoff.as_secs(), self.conf.ws_addr));
            warn!("party: Soloist ended with {:?}, restarting in {:?}", code, backoff);
            tokio::select! { _ = tokio::time::sleep(backoff) => {}, _ = self.restart.notified() => {} }
            backoff = (backoff * 2).min(Duration::from_secs(60));
        }
    }
}

#[cfg(test)]
mod tests {
    //! With a fake `soloist` script that records its arguments and stdin.
    use super::*;
    use crate::test_util::TestDb;

    fn fake(dir: &std::path::Path, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = dir.join("soloist");
        std::fs::write(&p, format!("#!/bin/sh\n{}\n", body)).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    async fn wait_for(p: &SoloistProcess, state: &str) -> PlayerProcess {
        for _ in 0..100 {
            let i = p.info();
            if i.state == state { return i; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("state {} not reached: {:?}", state, p.info());
    }

    #[test]
    fn addresses_and_binaries() {
        assert_eq!(ws_addr("ws://127.0.0.1:9090"), "127.0.0.1:9090");
        assert_eq!(ws_addr("ws://127.0.0.1:9090/x"), "127.0.0.1:9090");
        assert!(find_bin("sh").is_some());
        assert!(find_bin("/nonexistent/soloist").is_none());
        assert!(find_bin("soloist-gibt-es-nicht").is_none());
    }

    #[rocket::async_test]
    async fn starts_soloist_with_the_key_on_stdin_only() {
        let db = TestDb::new();
        let dir = db.dir.path();
        let record = dir.join("calls");
        let bin = fake(dir, &format!(
            "if [ \"$1\" = setup-api-key ]; then read k; echo \"key $k\" >> {r}; exit 0; fi\necho \"run $*\" >> {r}\necho hallo\nsleep 30",
            r = record.display()));
        let secrets = Arc::new(Secrets::new([2; 32], &db.uri));
        let p = SoloistProcess::new(ProcConfig { bin: bin.to_string_lossy().into(), device_name: "Soundshouter".into(),
                                                 ws_addr: "127.0.0.1:9999".into(), data_dir: None }, secrets.clone());
        tokio::spawn(p.clone().run());
        wait_for(&p, "no_key").await;

        secrets.set(secrets::SOLOIST_API_KEY, "spak_123").unwrap();
        p.restart();
        wait_for(&p, "running").await;
        for _ in 0..50 {
            if p.info().log.contains(&"hallo".to_string()) { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let calls = std::fs::read_to_string(&record).unwrap();
        assert_eq!(calls, "key spak_123\nrun --device-name Soundshouter --ws 127.0.0.1:9999\n", "no key on the command line");
        assert_eq!(p.info().log, ["hallo"]);

        // a new key: installed again, Soloist restarted
        secrets.set(secrets::SOLOIST_API_KEY, "spak_456").unwrap();
        p.restart();
        for _ in 0..100 {
            if std::fs::read_to_string(&record).unwrap().lines().count() >= 4 { break; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let calls = std::fs::read_to_string(&record).unwrap();
        assert!(calls.ends_with("key spak_456\nrun --device-name Soundshouter --ws 127.0.0.1:9999\n"), "{}", calls);
    }

    #[rocket::async_test]
    async fn a_running_soloist_is_taken_over() {
        let db = TestDb::new();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let record = db.dir.path().join("calls");
        let bin = fake(db.dir.path(), &format!("echo \"$*\" >> {}\n[ \"$1\" = setup-api-key ] && exit 0\nsleep 30", record.display()));
        let secrets = Arc::new(Secrets::new([2; 32], &db.uri));
        secrets.set(secrets::SOLOIST_API_KEY, "k").unwrap();
        let p = SoloistProcess::new(ProcConfig { bin: bin.to_string_lossy().into(), device_name: "S".into(),
                                                 ws_addr: addr, data_dir: Some(db.dir.path().to_path_buf()) }, secrets);
        tokio::spawn(p.clone().run());
        assert!(wait_for(&p, "running").await.message.contains("übernommen"));
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(!record.exists(), "no second Soloist, no key setup");
        // the old one ends: soundshouter starts its own
        drop(listener);
        for _ in 0..100 {
            if std::fs::read_to_string(&record).is_ok_and(|c| c.contains("--device-name")) { return; }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("no own Soloist started: {:?}", p.info());
    }

    #[rocket::async_test]
    async fn expired_build_and_missing_binary_are_reported() {
        let db = TestDb::new();
        let bin = fake(db.dir.path(), "[ \"$1\" = setup-api-key ] && exit 0\nexit 10");
        let secrets = Arc::new(Secrets::new([2; 32], &db.uri));
        secrets.set(secrets::SOLOIST_API_KEY, "k").unwrap();
        let p = SoloistProcess::new(ProcConfig { bin: bin.to_string_lossy().into(), device_name: "S".into(),
                                                 ws_addr: "127.0.0.1:9".into(), data_dir: None }, secrets.clone());
        tokio::spawn(p.clone().run());
        assert!(wait_for(&p, "expired").await.message.contains("abgelaufen"));

        let p = SoloistProcess::new(ProcConfig { bin: "/nonexistent/soloist".into(), device_name: "S".into(),
                                                 ws_addr: "127.0.0.1:9".into(), data_dir: None }, secrets);
        tokio::spawn(p.clone().run());
        assert!(wait_for(&p, "missing").await.message.contains("nicht gefunden"));
    }
}
