//! Runs the real `soundshouter` binary with a temporary HOME.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Self {
        Home { dir: tempfile::tempdir().unwrap() }
    }
    fn config_dir(&self) -> PathBuf { self.dir.path().join(".config/soundshouter") }
    fn data_dir(&self) -> PathBuf { self.dir.path().join(".local/share/soundshouter") }

    fn run(&self, args: &[&str]) -> Output {
        let out = Command::new(env!("CARGO_BIN_EXE_soundshouter"))
            .args(args)
            .env("HOME", self.dir.path())
            .env("XDG_CONFIG_HOME", self.dir.path().join(".config"))
            .env("XDG_DATA_HOME", self.dir.path().join(".local/share"))
            .env_remove("ROCKET_CONFIG")
            .output()
            .unwrap();
        assert!(out.status.success(), "{:?} failed: {}", args, String::from_utf8_lossy(&out.stderr));
        out
    }
}

fn exists(p: &Path) -> bool { p.exists() }

#[test]
fn first_start_creates_config_and_database() {
    let h = Home::new();
    let out = h.run(&["config", "--data-dir"]);
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), h.data_dir().to_str().unwrap());
    for f in ["config.toml", "Rocket.toml", "rumqttd.toml", "log4rs.yml"] {
        assert!(exists(&h.config_dir().join(f)), "{} missing", f);
    }
    assert!(exists(&h.data_dir().join("soundshouter.sqlite3")));
}

#[test]
fn reset_without_include_config_keeps_config() {
    let h = Home::new();
    h.run(&["config"]);
    std::fs::write(h.config_dir().join("config.toml"),
        std::fs::read_to_string(h.config_dir().join("config.toml")).unwrap() + "\n# my edit\n").unwrap();

    h.run(&["reset", "-y"]);
    assert!(!exists(&h.data_dir().join("soundshouter.sqlite3")));
    let conf = std::fs::read_to_string(h.config_dir().join("config.toml")).unwrap();
    assert!(conf.contains("# my edit"), "config must survive a plain reset");
}

#[test]
fn reset_with_include_config_deletes_config() {
    let h = Home::new();
    h.run(&["config"]);
    h.run(&["reset", "-y", "--include-config"]);
    assert!(!exists(&h.config_dir()));
    assert!(!exists(&h.data_dir()));
}

#[test]
fn reset_aborts_without_confirmation() {
    let h = Home::new();
    h.run(&["config"]);
    let out = Command::new(env!("CARGO_BIN_EXE_soundshouter"))
        .args(["reset"])
        .env("HOME", h.dir.path())
        .env("XDG_CONFIG_HOME", h.dir.path().join(".config"))
        .env("XDG_DATA_HOME", h.dir.path().join(".local/share"))
        .stdin(std::process::Stdio::null()) // empty answer
        .output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("aborted"));
    assert!(exists(&h.data_dir().join("soundshouter.sqlite3")));
}

#[test]
fn import_and_list() {
    let h = Home::new();
    let src = h.dir.path().join("import");
    std::fs::create_dir_all(src.join("Movies")).unwrap();
    // minimal silent WAV, 0.1 s mono 8 kHz
    let n: u32 = 800;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF"); wav.extend_from_slice(&(36 + n * 2).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt "); wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8000u32.to_le_bytes()); wav.extend_from_slice(&16000u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes()); wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data"); wav.extend_from_slice(&(n * 2).to_le_bytes());
    wav.resize(wav.len() + (n * 2) as usize, 0);
    std::fs::write(src.join("Movies/intro.wav"), &wav).unwrap();
    std::fs::write(src.join("loose.wav"), &wav).unwrap();

    h.run(&["import", src.to_str().unwrap()]);

    let jsonl = String::from_utf8(h.run(&["list", "jsonl"]).stdout).unwrap();
    let mut names: Vec<String> = jsonl.lines()
        .map(|l| serde_json::from_str::<serde_json::Value>(l).unwrap()["name"].as_str().unwrap().to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["intro", "loose"]);

    let paths = String::from_utf8(h.run(&["list", "paths"]).stdout).unwrap();
    for p in paths.lines() {
        assert!(Path::new(p).is_file(), "listed path {} must exist", p);
        assert!(p.starts_with(h.data_dir().join("sounds").to_str().unwrap()));
    }
}
