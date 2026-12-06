
mod broker;
mod db;
mod audio_player;
mod api;
mod error;
mod config;
mod import;
mod cli;
mod queue;
mod uploads;
mod treff;
mod leaderboard;
mod events;
mod control;
mod maintenance;
mod sounds_admin;
mod categories_admin;
mod party;
mod ticker;
#[cfg(test)]
mod test_util;

use std::io::Write;
use std::path::PathBuf;
use std::str::FromStr;
use clap::{Parser, Subcommand};
use log::info;
use crate::db::load_all_psounds;
use crate::config::{init_app};
use crate::import::import_sounds;
use crate::cli::run;

#[derive(Parser, Debug)]
#[clap(name = "soundshouter", version, about = concat!(r#"
| ================================================================================ |
|   ____                            _       _                    _                 |
|  / ___|   ___   _   _  _ __    __| | ___ | |__    ___   _   _ | |_   ___  _ __   |
|  \___ \  / _ \ | | | || '_ \  / _` |/ __|| '_ \  / _ \ | | | || __| / _ \| '__|  |
|   ___) || (_) || |_| || | | || (_| |\__ \| | | || (_) || |_| || |_ |  __/| |     |   
|  |____/  \___/  \__,_||_| |_| \__,_||___/|_| |_| \___/  \__,_| \__| \___||_|     |
| =================================== v"#, env!("CARGO_PKG_VERSION"), r#" ====================================== |
"#))]
struct Args {
    #[command(subcommand)]
    cmd: Option<Commands>,
}

// #[option(short = 'i',  help = "delete without confirmation", default_value = "false")]


#[derive(Subcommand, Debug)]
#[clap(name = "import")]
enum Commands {
    /// import sounds
    Import {
        #[arg(help = "directory with sound files to import")]
        path: PathBuf
    },
    /// list all available sounds
    List {
        #[arg(help = format!("output format [{}, {}]", Format::Jsonl.to_string(), Format::Paths.to_string()))]
        format: Format
    },
    /// config and data folder, which contains all configuration, the database and imported sound files
    Reset {
        #[arg(short = 'y', help = "delete without confirmation", default_value = "false")]
        yes: bool,
        #[arg(long = "include-config", help = "delete config files", default_value = "false")]
        include_config: bool,
    },
    /// print config
    Config {
        #[arg(long = "data-dir", help = "print data directory")]
        data_dir: bool,
    },
    /// copy the database and all sound files into a folder (works while the server runs)
    Backup {
        #[arg(help = "empty or new folder for the backup")]
        path: PathBuf
    },
    /// run api, web server, queue and audio player
    Serve,
}

#[derive(Debug, Clone)]
enum Format {
    Jsonl,
    Paths
}

impl FromStr for Format {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "jsonl" => Ok(Format::Jsonl),
            "paths" => Ok(Format::Paths),
            _ => Err(format!("invalid format: {}", s))
        }
    }
}

impl ToString for Format {
    fn to_string(&self) -> String {
        match self {
            Format::Jsonl => "jsonl".to_string(),
            Format::Paths => "paths".to_string(),
        }
    }
}

/// Deletes the data directory (database, imported sounds) and, only if
/// `include_config` is set, the configuration directory.
fn reset_dirs(dirs: &config::DirConfig, include_config: bool) -> std::io::Result<()> {
    std::fs::remove_dir_all(&dirs.data_dir)?;
    if include_config {
        std::fs::remove_dir_all(&dirs.config_dir)?;
    }
    Ok(())
}

fn main() {
    let args = Args::parse();

    let Some(cmd) = args.cmd else {
        // no command: show what there is instead of doing nothing
        use clap::CommandFactory;
        let _ = Args::command().print_help();
        return;
    };

    let (dirs, conf) = match init_app() {
        Ok(v) => v,
        Err(e) => {
            eprintln!("soundshouter: configuration could not be loaded: {}", e);
            std::process::exit(1);
        }
    };
    if let Err(e) = log4rs::init_file(&dirs.log_conf, Default::default()) {
        eprintln!("soundshouter: {}: {}", dirs.log_conf.display(), e);
        std::process::exit(1);
    }

    // create database if it doesn't exist,
    db::run_migration(&mut db::establish_connection(Some(&conf.general.db_uri)));

    {
        match cmd {
            Commands::Reset { yes, include_config } => {
                let input  = if yes {
                    "Y".to_string()
                } else {
                    let st = if include_config { "and configuration " } else { "" };
                    print!("Should all files {}be deleted? [Y]: ", st);

                    std::io::stdout().flush().unwrap();
                    let mut input = String::new();
                    std::io::stdin()
                        .read_line(&mut input)
                        .expect("Failed to read input");
                    input
                };

                match input.trim() {
                    "Y" => {
                        reset_dirs(&dirs, include_config).expect("failed to reset");
                    }
                    _ => {
                        println!("aborted");
                    }
                }
            },
            Commands::Import { path } => {
                // read path, create database if it doesn't exist
                import_sounds(&path, &conf.general.sound_file_path, &conf.general.db_uri);

            },
            Commands::List { format} => {
                match load_all_psounds(&conf.general.db_uri) {
                    Ok(soundlist) => {
                        soundlist.iter()
                            .for_each(|s| {
                                match format {
                                    Format::Jsonl => {
                                        if let Ok(snd) = serde_json::to_string(s) {
                                            println!("{}", snd);
                                        }
                                    }
                                    Format::Paths => {
                                        let pth = conf.general.sound_file_path.join(&s.path);
                                        if let Some(str) = pth.to_str(){
                                            println!("{}", str);
                                        }
                                    }
                                }
                            })
                    }
                    Err(e) => {
                        println!("No sounds available ({:?})", e);
                    }
                }
            },
            Commands::Config { data_dir } => {
                if data_dir {
                    println!("{}", dirs.data_dir.to_str().unwrap_or(""));
                }
            },
            Commands::Backup { path } => {
                match maintenance::backup(&conf, &path) {
                    Ok(files) => println!("backup written to {} (database and {} files)", path.display(), files),
                    Err(e) => {
                        eprintln!("soundshouter: {}", e);
                        std::process::exit(1);
                    }
                }
            },
            Commands::Serve => {
                info!("config: {:?}", dirs.config_dir);
                info!("data:   {:?}", dirs.data_dir);
                maintenance::cleanup_uploads(&conf, std::time::SystemTime::now());
                let mut conf = conf;
                // the key for the stored party credentials lives next to config.toml
                if let Some(p) = conf.party.as_mut() {
                    if p.key_file.is_none() { p.key_file = Some(dirs.config_dir.join("party.key")); }
                }
                run(dirs.queue_conf.to_string_lossy().into_owned(), conf);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn clap_definition_is_valid() {
        Args::command().debug_assert();
    }

    #[test]
    fn format_parses_and_prints() {
        assert!(matches!(Format::from_str("jsonl"), Ok(Format::Jsonl)));
        assert!(matches!(Format::from_str("paths"), Ok(Format::Paths)));
        assert!(Format::from_str("xml").is_err());
        assert_eq!(Format::Jsonl.to_string(), "jsonl");
        assert_eq!(Format::Paths.to_string(), "paths");
    }

    #[test]
    fn parses_subcommands() {
        let a = Args::try_parse_from(["soundshouter", "import", "/tmp/sounds"]).unwrap();
        assert!(matches!(a.cmd, Some(Commands::Import { path }) if path == PathBuf::from("/tmp/sounds")));

        let a = Args::try_parse_from(["soundshouter", "list", "paths"]).unwrap();
        assert!(matches!(a.cmd, Some(Commands::List { format: Format::Paths })));

        let a = Args::try_parse_from(["soundshouter", "reset", "-y", "--include-config"]).unwrap();
        assert!(matches!(a.cmd, Some(Commands::Reset { yes: true, include_config: true })));

        let a = Args::try_parse_from(["soundshouter", "reset"]).unwrap();
        assert!(matches!(a.cmd, Some(Commands::Reset { yes: false, include_config: false })));

        let a = Args::try_parse_from(["soundshouter", "config", "--data-dir"]).unwrap();
        assert!(matches!(a.cmd, Some(Commands::Config { data_dir: true })));

        let a = Args::try_parse_from(["soundshouter", "backup", "/tmp/b"]).unwrap();
        assert!(matches!(a.cmd, Some(Commands::Backup { path }) if path == PathBuf::from("/tmp/b")));

        let a = Args::try_parse_from(["soundshouter", "serve"]).unwrap();
        assert!(matches!(a.cmd, Some(Commands::Serve)));

        let a = Args::try_parse_from(["soundshouter"]).unwrap();
        assert!(a.cmd.is_none());
    }

    fn dirs_in(root: &std::path::Path) -> config::DirConfig {
        let config_dir = root.join("config");
        let data_dir = root.join("data");
        std::fs::create_dir_all(&config_dir).unwrap();
        std::fs::create_dir_all(data_dir.join("sounds")).unwrap();
        std::fs::write(config_dir.join("config.toml"), "x").unwrap();
        std::fs::write(data_dir.join("soundshouter.sqlite3"), "x").unwrap();
        config::DirConfig {
            queue_conf: config_dir.join("rumqttd.toml"),
            log_conf: config_dir.join("log4rs.yml"),
            config_dir,
            data_dir,
        }
    }

    /// Used to delete the config directory even without --include-config.
    #[test]
    fn reset_keeps_config_by_default() {
        let root = tempfile::tempdir().unwrap();
        let dirs = dirs_in(root.path());
        reset_dirs(&dirs, false).unwrap();
        assert!(!dirs.data_dir.exists());
        assert!(dirs.config_dir.join("config.toml").exists());
    }

    #[test]
    fn reset_with_include_config_deletes_both() {
        let root = tempfile::tempdir().unwrap();
        let dirs = dirs_in(root.path());
        reset_dirs(&dirs, true).unwrap();
        assert!(!dirs.data_dir.exists());
        assert!(!dirs.config_dir.exists());
    }

    #[test]
    fn rejects_invalid_arguments() {
        assert!(Args::try_parse_from(["soundshouter", "list", "xml"]).is_err());
        assert!(Args::try_parse_from(["soundshouter", "list"]).is_err());
        assert!(Args::try_parse_from(["soundshouter", "import"]).is_err());
        assert!(Args::try_parse_from(["soundshouter", "unknown"]).is_err());
    }
}
