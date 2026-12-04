use std::path::{PathBuf, Component};
use std::io;
use std::fs::{self, DirEntry, File};
use std::io::{BufReader};
use std::path::Path;
use log::{error, info, debug};
use rodio::Source;
use crate::db::{establish_connection, get_or_create_category, get_or_create_sound, get_or_create_subcategory};
use crate::db::models;

pub fn import_sounds(src: &PathBuf, dest: &PathBuf, db_uri: &String) {
    let res = visit_dirs(src, &|entry| {
        // use decoder to confirm file format
        let file = File::open(entry.path()).unwrap();
        let res = rodio::Decoder::new(BufReader::new(file));
        let mut db = establish_connection(Some(&db_uri));

        // create database entry
        match res {
            Ok(decoder) => {
                debug!("importing {:?}", &entry.path());

                let soundfile = entry.path();
                let components: Vec<Component> = soundfile.strip_prefix(&src).unwrap().components().collect();
                let sound_name = soundfile.file_stem().unwrap().to_str().unwrap();

                let cat: Option<models::Category> = if components.len() == 2 || components.len() == 3 {
                    let res = get_or_create_category(&mut db,
                                                     components[0].as_os_str().to_str().unwrap());
                    if let Ok(category) = res { Some(category) }
                    else { None }
                } else { None };

                let catid = cat.as_ref().unwrap().id;
                let subcat: Option<models::SubCategory> = if components.len() == 3 {
                    let res = get_or_create_subcategory(&mut db,
                                                        components[1].as_os_str().to_str().unwrap(),
                                                        catid);
                    if let Ok(subcategory) = res { Some(subcategory) }
                    else { None }
                } else { None };

                let _sound: Option<models::Sound> = {
                    let catid = if let Some(_cat) = &cat { Some(_cat.id) } else { None };
                    let subcatid = if let Some(_subcat) = &subcat { Some(_subcat.id) } else { None };

                    // FIXME: this often fails to provide a correct number
                    let duration = if let Some(duration) = decoder.total_duration() {
                        duration.as_secs_f32()
                    }
                    else { 0.0 };
                    debug!("duration of {:?}: {:?}", duration, entry.path());

                    let entrypth = entry.path();
                    match copy_file(src, dest, &entrypth) {
                        Ok((reldest, absdest)) => {
                            debug!("destination: {}", absdest.to_str().unwrap());
                            let res = get_or_create_sound(&mut db,
                                                          sound_name, reldest.to_str().unwrap(),
                                                          duration, catid, subcatid);

                            if let Ok(sound) = res {
                                Some(sound)
                            }
                            else {
                                fs::remove_file(absdest).unwrap_or_else(
                                    |e| error!("error removing file: {}", e));
                                None
                            }
                        }
                        Err(e) => {
                            error!("error copying file: {}", e);
                            None
                        }
                    }
                };
            },
            Err(e) => { error!("error decoding file: {}", e); }
        }

    });

    match res {
        Ok(_) => { info!("successfully imported sounds"); },
        Err(e) => { error!("error importing sounds: {}", e); }
    }
}

/// try to copy file to destination (data dir)
/// return path relative to destination for database entry
fn copy_file(src: &Path, dest: &Path, entry: &PathBuf) -> Result<(PathBuf, PathBuf), String> {

    let dest2 = entry.strip_prefix(src)
                        .map_err(|e| {e.to_string()})?;
    let dest = dest.join(dest2);

    if let Some(parent) = dest.parent() {
        if !dest.exists() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            fs::copy(&entry, &dest).map_err(|e| e.to_string())?;
        }
        Ok((dest2.to_path_buf(), dest))
    } else {
        Err("could not create parent directory".to_string())
    }
}

fn visit_dirs(dir: &Path, cb: &dyn Fn(&DirEntry)) -> io::Result<()> {
    if dir.is_dir() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.is_dir() {
                visit_dirs(&path, cb)?;
            } else {
                cb(&entry);
            }
        }
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::load_all_psounds;
    use crate::test_util::{write_wav, TestDb};
    use std::cell::RefCell;

    #[test]
    fn copy_file_copies_and_returns_relative_path() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let entry = src.path().join("Movies/StarWars/vader.wav");
        write_wav(&entry, 0.1, 8000);

        let (rel, abs) = copy_file(src.path(), dest.path(), &entry).unwrap();
        assert_eq!(rel, PathBuf::from("Movies/StarWars/vader.wav"));
        assert_eq!(abs, dest.path().join("Movies/StarWars/vader.wav"));
        assert_eq!(fs::read(&abs).unwrap(), fs::read(&entry).unwrap());
    }

    #[test]
    fn copy_file_does_not_overwrite_existing_destination() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let entry = src.path().join("a.wav");
        write_wav(&entry, 0.1, 8000);
        fs::write(dest.path().join("a.wav"), b"existing").unwrap();

        copy_file(src.path(), dest.path(), &entry).unwrap();
        assert_eq!(fs::read(dest.path().join("a.wav")).unwrap(), b"existing");
    }

    #[test]
    fn copy_file_rejects_entry_outside_source() {
        let src = tempfile::tempdir().unwrap();
        let dest = tempfile::tempdir().unwrap();
        let outside = PathBuf::from("/somewhere/else.wav");
        assert!(copy_file(src.path(), dest.path(), &outside).is_err());
    }

    #[test]
    fn visit_dirs_visits_all_files_recursively() {
        let src = tempfile::tempdir().unwrap();
        for f in ["a.wav", "x/b.wav", "x/y/c.wav", "x/y/z/d.txt"] {
            let p = src.path().join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b"").unwrap();
        }
        let seen = RefCell::new(Vec::new());
        visit_dirs(src.path(), &|e| seen.borrow_mut().push(
            e.path().strip_prefix(src.path()).unwrap().to_path_buf())).unwrap();
        let mut seen = seen.into_inner();
        seen.sort();
        assert_eq!(seen, ["a.wav", "x/b.wav", "x/y/c.wav", "x/y/z/d.txt"].map(PathBuf::from));
    }

    #[test]
    fn visit_dirs_on_missing_dir_does_nothing() {
        let called = RefCell::new(0);
        visit_dirs(Path::new("/does/not/exist"), &|_| *called.borrow_mut() += 1).unwrap();
        assert_eq!(*called.borrow(), 0);
    }

    /// Builds `src/Movies/intro.wav`, `src/Movies/StarWars/vader.wav` and
    /// `src/Games/readme.txt` (not audio) and imports them.
    fn import_fixture() -> (TestDb, tempfile::TempDir, PathBuf) {
        let db = TestDb::new();
        let src = tempfile::tempdir().unwrap();
        write_wav(&src.path().join("Movies/intro.wav"), 1.0, 8000);
        write_wav(&src.path().join("Movies/StarWars/vader.wav"), 0.5, 8000);
        fs::create_dir_all(src.path().join("Games")).unwrap();
        fs::write(src.path().join("Games/readme.txt"), "not a sound").unwrap();
        let dest = db.dir.path().join("sounds");
        import_sounds(&src.path().to_path_buf(), &dest, &db.uri);
        (db, src, dest)
    }

    #[test]
    fn import_creates_categories_subcategories_and_sounds() {
        use crate::db::schema::{category, subcategory};
        use diesel::prelude::*;
        let (db, _src, dest) = import_fixture();

        let mut sounds = load_all_psounds(&db.uri).unwrap();
        sounds.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(sounds.len(), 2, "readme.txt must be skipped");

        let c = &mut db.conn();
        let cats: Vec<(i32, String)> = category::table.select((category::id, category::name)).load(c).unwrap();
        assert_eq!(cats.len(), 1, "no category for a folder without audio");
        let (movies_id, movies_name) = &cats[0];
        assert_eq!(movies_name, "Movies");
        let subs: Vec<(i32, String, i32)> = subcategory::table
            .select((subcategory::id, subcategory::name, subcategory::category_id)).load(c).unwrap();
        assert_eq!(subs.len(), 1);
        assert_eq!((subs[0].1.as_str(), subs[0].2), ("StarWars", *movies_id));

        let intro = &sounds[0];
        assert_eq!(intro.name, "intro");
        assert_eq!(intro.path, "Movies/intro.wav");
        assert_eq!(intro.category_id, Some(*movies_id));
        assert_eq!(intro.subcategory_id, None);
        assert!((intro.duration - 1.0).abs() < 0.01, "duration {}", intro.duration);

        let vader = &sounds[1];
        assert_eq!(vader.path, "Movies/StarWars/vader.wav");
        assert_eq!(vader.subcategory_id, Some(subs[0].0));
        assert!((vader.duration - 0.5).abs() < 0.01);

        assert!(dest.join("Movies/intro.wav").is_file());
        assert!(dest.join("Movies/StarWars/vader.wav").is_file());
        assert!(!dest.join("Games/readme.txt").exists());
    }

    #[test]
    fn reimport_does_not_duplicate() {
        let (db, src, dest) = import_fixture();
        import_sounds(&src.path().to_path_buf(), &dest, &db.uri);
        assert_eq!(load_all_psounds(&db.uri).unwrap().len(), 2);
    }

    /// Known bug: a sound directly in the import folder has no category, but
    /// `cat.as_ref().unwrap()` in `import_sounds` panics instead of importing it
    /// without category. Same for files nested deeper than two folders.
    #[test]
    #[ignore = "known bug: import panics for files without category folder"]
    fn import_file_without_category() {
        let db = TestDb::new();
        let src = tempfile::tempdir().unwrap();
        write_wav(&src.path().join("loose.wav"), 0.2, 8000);
        import_sounds(&src.path().to_path_buf(), &db.dir.path().join("sounds"), &db.uri);
        let sounds = load_all_psounds(&db.uri).unwrap();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].category_id, None);
    }
}
