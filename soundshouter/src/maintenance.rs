//! Housekeeping: a backup of database and sound files, and cleaning up after old uploads.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{Duration, SystemTime};

use diesel::prelude::*;
use log::{info, warn};

use crate::config::Config;
use crate::db::establish_connection;

/// Decided uploads (approved/rejected rows for "Meine Uploads") are kept this long.
const KEEP_DECIDED_DAYS: u32 = 90;
/// Files in the upload folder without a waiting upload are deleted when older than this.
const ORPHAN_AGE: Duration = Duration::from_secs(24 * 3600);

/// Copies `src` into `dest` recursively; returns the number of files.
fn copy_dir(src: &Path, dest: &Path) -> io::Result<u64> {
    let mut n = 0;
    if !src.is_dir() {
        return Ok(0);
    }
    fs::create_dir_all(dest)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dest.join(entry.file_name());
        if entry.path().is_dir() {
            n += copy_dir(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
            n += 1;
        }
    }
    Ok(n)
}

/// Writes a consistent copy of the database (also while the server runs) and copies the
/// sound, upload and originals folders into `target`. Refuses to overwrite a backup.
pub fn backup(config: &Config, target: &Path) -> Result<u64, String> {
    fs::create_dir_all(target).map_err(|e| format!("{}: {}", target.display(), e))?;
    let db_target = target.join("soundshouter.sqlite3");
    if db_target.exists() {
        return Err(format!("{} already exists: choose an empty folder", db_target.display()));
    }
    let db_str = db_target.to_str().ok_or("backup path is not valid UTF-8")?;

    let mut conn = establish_connection(Some(&config.general.db_uri));
    diesel::sql_query(format!("VACUUM INTO '{}'", db_str.replace('\'', "''")))
        .execute(&mut conn)
        .map_err(|e| format!("database backup failed: {}", e))?;

    let mut files = 0;
    let sounds = &config.general.sound_file_path;
    files += copy_dir(sounds, &target.join("sounds")).map_err(|e| format!("copying sounds failed: {}", e))?;
    if let Some(data) = sounds.parent() {
        for folder in ["uploads", "originals"] {
            files += copy_dir(&data.join(folder), &target.join(folder))
                .map_err(|e| format!("copying {} failed: {}", folder, e))?;
        }
    }
    Ok(files)
}

/// Removes rows of uploads that were decided long ago and files in the upload folder
/// that no waiting upload refers to (left over from a crash or a failed request).
/// Returns (rows, files) removed. Errors are logged; the server starts anyway.
pub fn cleanup_uploads(config: &Config, now: SystemTime) -> (usize, usize) {
    let mut conn = establish_connection(Some(&config.general.db_uri));
    let rows = diesel::sql_query(format!(
        "DELETE FROM upload WHERE status != 'pending' AND decided_at IS NOT NULL \
         AND decided_at < datetime('now', '-{} days')", KEEP_DECIDED_DAYS))
        .execute(&mut conn)
        .unwrap_or_else(|e| { warn!("could not clean up old uploads: {}", e); 0 });

    let waiting: Vec<String> = {
        use crate::db::schema::upload::dsl::*;
        match upload.filter(status.eq("pending")).select(file).load(&mut conn) {
            Ok(f) => f,
            Err(e) => {
                warn!("could not list waiting uploads: {}", e);
                return (rows, 0);
            }
        }
    };
    let mut files = 0;
    if let Ok(dir) = fs::read_dir(config.upload_dir()) {
        for entry in dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let old = entry.metadata().and_then(|m| m.modified()).ok()
                .and_then(|m| now.duration_since(m).ok())
                .is_some_and(|age| age > ORPHAN_AGE);
            if entry.path().is_file() && old && !waiting.contains(&name) && fs::remove_file(entry.path()).is_ok() {
                files += 1;
            }
        }
    }
    if rows > 0 || files > 0 {
        info!("cleanup: removed {} old upload rows and {} orphaned upload files", rows, files);
    }
    (rows, files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::{test_config, write_wav, TestDb};

    fn insert_upload(db: &TestDb, file_name: &str, status_: &str, decided: Option<&str>) {
        diesel::sql_query(format!(
            "INSERT INTO upload (name, category, file, duration, size, status, decided_at) \
             VALUES ('n', 'c', '{}', 1.0, 10, '{}', {})",
            file_name, status_, decided.map(|d| format!("datetime('now', '{}')", d)).unwrap_or("NULL".into())))
            .execute(&mut db.conn()).unwrap();
    }

    #[test]
    fn backup_copies_database_and_files_and_does_not_overwrite() {
        let db = TestDb::new();
        db.seed(2);
        let conf = test_config(&db.uri, db.dir.path().join("data/sounds"), 1, "t");
        write_wav(&conf.general.sound_file_path.join("cat/sound_01.wav"), 0.1, 8000);
        write_wav(&conf.upload_dir().join("upload-1.wav"), 0.1, 8000);

        let target = db.dir.path().join("backup");
        assert_eq!(backup(&conf, &target), Ok(2));
        assert!(target.join("sounds/cat/sound_01.wav").is_file());
        assert!(target.join("uploads/upload-1.wav").is_file());
        let copy = target.join("soundshouter.sqlite3").to_str().unwrap().to_string();
        assert_eq!(crate::db::load_all_psounds(&copy).unwrap().len(), 2, "the copy is a complete database");

        assert!(backup(&conf, &target).unwrap_err().contains("already exists"));
    }

    #[test]
    fn cleanup_removes_old_decisions_and_orphaned_files_only() {
        let db = TestDb::new();
        let conf = test_config(&db.uri, db.dir.path().join("data/sounds"), 1, "t");
        let dir = conf.upload_dir();
        for f in ["waiting.wav", "orphan.wav"] {
            write_wav(&dir.join(f), 0.1, 8000);
        }
        insert_upload(&db, "waiting.wav", "pending", None);
        insert_upload(&db, "old.wav", "rejected", Some("-200 days"));
        insert_upload(&db, "recent.wav", "approved", Some("-2 days"));

        // files are young: nothing is deleted yet
        assert_eq!(cleanup_uploads(&conf, SystemTime::now()), (1, 0));
        assert!(dir.join("orphan.wav").exists());

        let later = SystemTime::now() + Duration::from_secs(2 * 24 * 3600);
        assert_eq!(cleanup_uploads(&conf, later), (0, 1));
        assert!(!dir.join("orphan.wav").exists());
        assert!(dir.join("waiting.wav").exists(), "files of waiting uploads stay");

        let left: i64 = {
            use crate::db::schema::upload::dsl::*;
            upload.count().get_result(&mut db.conn()).unwrap()
        };
        assert_eq!(left, 2);
    }
}
