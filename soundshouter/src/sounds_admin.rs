//! Admin: manage sounds that are already approved or imported.
//!
//! * Withdraw (`hide`): the sound disappears from `/sounds` and cannot be played any
//!   more (`/play`, `/treff/play`, the player); the file and the play count stay.
//!   `show` restores it. `DELETE` removes it for good (file and backup too).
//! * Trim: the web app cuts the snippet in the browser and sends it as WAV; the file
//!   is replaced atomically (temp file + rename) and the duration updated. The first
//!   trim keeps the original under `originals/` next to the sound folder; "restore
//!   original" puts it back.
//! * Name and category can be corrected.
//!
//! All endpoints need the admin secret (`X-Admin-Secret`).

use std::fs;
use std::path::{Path, PathBuf};

use diesel::prelude::*;
use log::info;
use rocket::form::{Form, FromForm};
use rocket::fs::{NamedFile, TempFile};
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::serde::{Deserialize, Serialize};
use rocket::{delete, get, patch, post, State};
use utoipa::ToSchema;

use crate::config::Config;
use crate::db::Db;
use crate::events::Events;
use crate::uploads::{audio_duration, clean_name, slug, Admin, UploadError};

/// A sound as the admin sees it.
#[derive(Queryable, Selectable, Serialize, ToSchema, Debug, Clone)]
#[diesel(table_name = crate::db::schema::sound)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct AdminSound {
    pub id: i32,
    pub name: String,
    #[serde(skip)]
    #[schema(ignore)]
    pub path: String,
    pub duration: f32,
    pub play_count: i32,
    pub category_id: Option<i32>,
    pub subcategory_id: Option<i32>,
    /// withdrawn by an admin
    pub hidden: bool,
    #[serde(skip)]
    #[schema(ignore)]
    pub original: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct AdminSoundRow {
    #[serde(flatten)]
    pub sound: AdminSound,
    /// a backup of the untrimmed file exists ("restore original")
    pub has_original: bool,
}

#[derive(Serialize, ToSchema)]
pub struct SoundPage {
    pub total: i64,
    pub items: Vec<AdminSoundRow>,
}

fn row(s: AdminSound) -> AdminSoundRow {
    let has_original = s.original.is_some();
    AdminSoundRow { sound: s, has_original }
}

fn internal<E: std::fmt::Display>(e: E) -> UploadError { UploadError::Internal(e.to_string()) }

async fn load(db: &Db, sound_id: i32) -> Result<AdminSound, UploadError> {
    db.run(move |c| {
        use crate::db::schema::sound::dsl::*;
        sound.find(sound_id).select(AdminSound::as_select()).first(c).optional()
    }).await.map_err(internal)?.ok_or(UploadError::NotFound)
}

/// Folder for the backups of trimmed sounds (next to the sound folder).
fn originals_dir(config: &Config) -> PathBuf {
    config.general.sound_file_path.parent().map(|p| p.join("originals")).unwrap_or_else(|| PathBuf::from("originals"))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/sounds",
    params(("q" = Option<String>, Query, description = "part of the name (case does not matter)"),
           ("category" = Option<i32>, Query, description = "category id"),
           ("limit" = Option<u32>, Query, description = "1–200, default 25"),
           ("skip" = Option<u32>, Query, description = "offset")),
    responses((status = 200, description = "All sounds incl. withdrawn ones", body = SoundPage),
              (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[get("/admin/sounds?<q>&<category>&<limit>&<skip>")]
pub async fn list_sounds(_admin: Admin, db: Db, q: Option<&str>, category: Option<i32>, limit: Option<u32>, skip: Option<u32>)
    -> Result<Json<SoundPage>, UploadError> {
    let pattern = format!("%{}%", q.unwrap_or("").trim().replace('%', "").replace('_', ""));
    let limit = limit.unwrap_or(25).clamp(1, 200) as i64;
    let skip = skip.unwrap_or(0) as i64;
    let (total, items) = db.run(move |c| {
        use crate::db::schema::sound::dsl::*;
        let filtered = || {
            let mut query = sound.into_boxed();
            query = query.filter(name.like(pattern.clone()));
            if let Some(cat) = category { query = query.filter(category_id.eq(cat)); }
            query
        };
        let total: i64 = filtered().count().get_result(c)?;
        let items = filtered().order(name.asc()).limit(limit).offset(skip).select(AdminSound::as_select()).load(c)?;
        Ok::<_, diesel::result::Error>((total, items))
    }).await.map_err(internal)?;
    Ok(Json(SoundPage { total, items: items.into_iter().map(row).collect() }))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/sounds/{id}/audio",
    params(("id" = i32, Path, description = "sound id")),
    responses((status = 200, description = "The audio file"), (status = 404, description = "Unknown sound")),
    security(("admin_secret" = []))
)]
#[get("/admin/sounds/<sound_id>/audio")]
pub async fn sound_audio(_admin: Admin, db: Db, config: &State<Config>, sound_id: i32) -> Result<NamedFile, UploadError> {
    let s = load(&db, sound_id).await?;
    NamedFile::open(config.general.sound_file_path.join(&s.path)).await.map_err(|_| UploadError::NotFound)
}

async fn set_hidden(db: &Db, sound_id: i32, value: bool) -> Result<AdminSound, UploadError> {
    load(db, sound_id).await?;
    db.run(move |c| {
        use crate::db::schema::sound::dsl::*;
        diesel::update(sound.find(sound_id)).set(hidden.eq(value)).execute(c)
    }).await.map_err(internal)?;
    load(db, sound_id).await
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/sounds/{id}/hide",
    params(("id" = i32, Path, description = "sound id")),
    responses((status = 200, description = "Withdrawn: not listed and not playable any more", body = AdminSoundRow),
              (status = 404, description = "Unknown sound")),
    security(("admin_secret" = []))
)]
#[post("/admin/sounds/<sound_id>/hide")]
pub async fn hide_sound(_admin: Admin, db: Db, events: &State<Events>, sound_id: i32) -> Result<Json<AdminSoundRow>, UploadError> {
    let s = set_hidden(&db, sound_id, true).await?;
    info!("sound {} withdrawn", sound_id);
    events.changed(sound_id, "hidden");
    Ok(Json(row(s)))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/sounds/{id}/show",
    params(("id" = i32, Path, description = "sound id")),
    responses((status = 200, description = "Restored", body = AdminSoundRow), (status = 404, description = "Unknown sound")),
    security(("admin_secret" = []))
)]
#[post("/admin/sounds/<sound_id>/show")]
pub async fn show_sound(_admin: Admin, db: Db, events: &State<Events>, sound_id: i32) -> Result<Json<AdminSoundRow>, UploadError> {
    let s = set_hidden(&db, sound_id, false).await?;
    events.changed(sound_id, "shown");
    Ok(Json(row(s)))
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/sounds/{id}",
    params(("id" = i32, Path, description = "sound id")),
    responses((status = 204, description = "Deleted for good (file and backup too)"), (status = 404, description = "Unknown sound")),
    security(("admin_secret" = []))
)]
#[delete("/admin/sounds/<sound_id>")]
pub async fn delete_sound(_admin: Admin, db: Db, config: &State<Config>, events: &State<Events>, sound_id: i32) -> Result<Status, UploadError> {
    let s = load(&db, sound_id).await?;
    db.run(move |c| {
        use crate::db::schema::sound::dsl::*;
        diesel::delete(sound.find(sound_id)).execute(c)
    }).await.map_err(internal)?;
    let _ = fs::remove_file(config.general.sound_file_path.join(&s.path));
    if let Some(o) = &s.original { let _ = fs::remove_file(originals_dir(config).join(o)); }
    info!("sound {} ({}) deleted", sound_id, s.name);
    events.changed(sound_id, "deleted");
    Ok(Status::NoContent)
}

/// Corrections of name and category.
#[derive(Deserialize, ToSchema, Default)]
pub struct SoundChanges {
    pub name: Option<String>,
    pub category: Option<String>,
    /// empty string = no subcategory
    pub subcategory: Option<String>,
}

#[utoipa::path(
    patch,
    path = "/api/v1/admin/sounds/{id}",
    params(("id" = i32, Path, description = "sound id")),
    request_body = SoundChanges,
    responses((status = 200, description = "Changed", body = AdminSoundRow), (status = 404, description = "Unknown sound"),
              (status = 422, description = "Invalid name or category")),
    security(("admin_secret" = []))
)]
#[patch("/admin/sounds/<sound_id>", data = "<changes>")]
pub async fn change_sound(_admin: Admin, db: Db, events: &State<Events>, sound_id: i32, changes: Json<SoundChanges>)
    -> Result<Json<AdminSoundRow>, UploadError> {
    load(&db, sound_id).await?;
    let new_name = match &changes.name { Some(n) => clean_name(n, "Name", true)?, None => None };
    let new_cat = match &changes.category { Some(n) => clean_name(n, "Kategorie", true)?, None => None };
    let new_sub = match &changes.subcategory { Some(n) => Some(clean_name(n, "Unterkategorie", false)?), None => None };
    db.run(move |c| c.transaction(|c| {
        use crate::db::{get_or_create_category, get_or_create_subcategory};
        use crate::db::schema::sound::dsl::*;
        if let Some(n) = new_name { diesel::update(sound.find(sound_id)).set(name.eq(n)).execute(c)?; }
        let cat_id: Option<i32> = match new_cat {
            Some(cat) => {
                let cat = get_or_create_category(c, &cat)?;
                diesel::update(sound.find(sound_id)).set(category_id.eq(Some(cat.id))).execute(c)?;
                Some(cat.id)
            }
            None => sound.find(sound_id).select(category_id).first::<Option<i32>>(c)?,
        };
        if let Some(sub) = new_sub {
            let sub_id = match (sub, cat_id) {
                (Some(s), Some(cid)) => Some(get_or_create_subcategory(c, &s, cid)?.id),
                _ => None,
            };
            diesel::update(sound.find(sound_id)).set(subcategory_id.eq(sub_id)).execute(c)?;
        }
        Ok::<_, diesel::result::Error>(())
    })).await.map_err(internal)?;
    events.changed(sound_id, "changed");
    Ok(Json(row(load(&db, sound_id).await?)))
}

#[derive(FromForm)]
pub struct AudioForm<'r> {
    pub file: TempFile<'r>,
}

/// Request body of `POST /admin/sounds/{id}/audio` (multipart/form-data).
#[derive(ToSchema)]
#[allow(dead_code)]
pub struct AudioFormDoc {
    /// the trimmed snippet (WAV from the web app)
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
}

/// relative path of the sound with another extension
fn with_ext(rel: &str, ext: &str) -> String {
    Path::new(rel).with_extension(ext).to_string_lossy().into_owned()
}

/// Writes `source` to `sound_dir/rel` atomically (copy to a temp file next to it, rename).
fn replace_atomically(source: &Path, sound_dir: &Path, rel: &str) -> std::io::Result<()> {
    let target = sound_dir.join(rel);
    if let Some(dir) = target.parent() { fs::create_dir_all(dir)?; }
    let tmp = target.with_extension(format!("tmp-{:08x}", rand::random::<u32>()));
    fs::copy(source, &tmp)?;
    fs::rename(&tmp, &target).inspect_err(|_| { let _ = fs::remove_file(&tmp); })
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/sounds/{id}/audio",
    params(("id" = i32, Path, description = "sound id")),
    request_body(content = AudioFormDoc, content_type = "multipart/form-data"),
    responses((status = 200, description = "Trimmed: file replaced, duration updated; the first trim keeps the original", body = AdminSoundRow),
              (status = 404, description = "Unknown sound"), (status = 413, description = "Too large"),
              (status = 422, description = "Not a readable audio file")),
    security(("admin_secret" = []))
)]
#[post("/admin/sounds/<sound_id>/audio", data = "<form>")]
pub async fn trim_sound(_admin: Admin, db: Db, config: &State<Config>, events: &State<Events>, sound_id: i32,
                        mut form: Form<AudioForm<'_>>) -> Result<Json<AdminSoundRow>, UploadError> {
    let s = load(&db, sound_id).await?;
    let limits = config.upload_limits();
    if form.file.len() == 0 { return Err(UploadError::Invalid("Datei ist leer".into())); }
    if form.file.len() > limits.max_bytes { return Err(UploadError::TooLarge(format!("Datei ist größer als {} Bytes", limits.max_bytes))); }
    let incoming = std::env::temp_dir().join(format!("soundshouter-trim-{:016x}.wav", rand::random::<u64>()));
    form.file.move_copy_to(&incoming).await.map_err(internal)?;
    let check = { let p = incoming.clone(); rocket::tokio::task::spawn_blocking(move || audio_duration(&p)).await.map_err(internal)? };
    let duration = match check {
        Ok(d) if d > 0.0 => d,
        _ => { let _ = fs::remove_file(&incoming); return Err(UploadError::Invalid("Datei ist keine lesbare Audiodatei".into())); }
    };

    let sound_dir = config.general.sound_file_path.clone();
    let originals = originals_dir(config);
    let old_rel = s.path.clone();
    let new_rel = with_ext(&old_rel, "wav");
    // keep the untrimmed file once
    let mut original = s.original.clone();
    if original.is_none() {
        let ext = Path::new(&old_rel).extension().and_then(|e| e.to_str()).unwrap_or("wav");
        let name = format!("{}-{}.{}", sound_id, slug(&s.name), ext);
        fs::create_dir_all(&originals).map_err(internal)?;
        fs::copy(sound_dir.join(&old_rel), originals.join(&name)).map_err(internal)?;
        original = Some(name);
    }
    let res = replace_atomically(&incoming, &sound_dir, &new_rel);
    let _ = fs::remove_file(&incoming);
    res.map_err(internal)?;
    if new_rel != old_rel { let _ = fs::remove_file(sound_dir.join(&old_rel)); }

    let rel = new_rel.clone();
    db.run(move |c| {
        use crate::db::schema::sound::dsl as sd;
        diesel::update(sd::sound.find(sound_id))
            .set((sd::path.eq(rel), sd::duration.eq(duration), sd::original.eq(original)))
            .execute(c)
    }).await.map_err(internal)?;
    info!("sound {} trimmed to {:.2} s", sound_id, duration);
    events.changed(sound_id, "changed");
    Ok(Json(row(load(&db, sound_id).await?)))
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/sounds/{id}/restore",
    params(("id" = i32, Path, description = "sound id")),
    responses((status = 200, description = "The untrimmed original is back", body = AdminSoundRow),
              (status = 404, description = "Unknown sound or no original kept")),
    security(("admin_secret" = []))
)]
#[post("/admin/sounds/<sound_id>/restore")]
pub async fn restore_original(_admin: Admin, db: Db, config: &State<Config>, events: &State<Events>, sound_id: i32)
    -> Result<Json<AdminSoundRow>, UploadError> {
    let s = load(&db, sound_id).await?;
    let Some(orig) = s.original.clone() else { return Err(UploadError::NotFound) };
    let backup = originals_dir(config).join(&orig);
    let ext = backup.extension().and_then(|e| e.to_str()).unwrap_or("wav").to_string();
    let duration = { let p = backup.clone(); rocket::tokio::task::spawn_blocking(move || audio_duration(&p)).await.map_err(internal)? }
        .map_err(|_| UploadError::NotFound)?;
    let sound_dir = config.general.sound_file_path.clone();
    let new_rel = with_ext(&s.path, &ext);
    replace_atomically(&backup, &sound_dir, &new_rel).map_err(internal)?;
    if new_rel != s.path { let _ = fs::remove_file(sound_dir.join(&s.path)); }
    let _ = fs::remove_file(&backup);
    let rel = new_rel.clone();
    db.run(move |c| {
        use crate::db::schema::sound::dsl as sd;
        diesel::update(sd::sound.find(sound_id))
            .set((sd::path.eq(rel), sd::duration.eq(duration), sd::original.eq(None::<String>)))
            .execute(c)
    }).await.map_err(internal)?;
    events.changed(sound_id, "changed");
    Ok(Json(row(load(&db, sound_id).await?)))
}

/// true if the sound exists and was withdrawn (then it must not be played)
pub async fn is_hidden(db: &Db, sound_id: u32) -> bool {
    let id = sound_id as i32;
    db.run(move |c| {
        use crate::db::schema::sound::dsl;
        dsl::sound.find(id).select(dsl::hidden).first::<bool>(c).optional()
    }).await.ok().flatten().unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::db::get_or_create_sound;
    use crate::test_util::{test_config, write_wav, TestDb, TEST_ADMIN_SECRET};
    use rocket::http::{ContentType, Header, Status};
    use rocket::local::blocking::Client;
    use serde_json::Value;

    struct Env { _db: TestDb, client: Client, sound_dir: PathBuf, originals: PathBuf, id: i32 }

    /// one sound "vader" (2 s WAV) in category Movies
    fn env() -> Env {
        let db = TestDb::new();
        let sound_dir = db.dir.path().join("data/sounds");
        fs::create_dir_all(sound_dir.join("movies")).unwrap();
        write_wav(&sound_dir.join("movies/vader.wav"), 2.0, 8000);
        let cat = crate::db::get_or_create_category(&mut db.conn(), "Movies").unwrap();
        let s = get_or_create_sound(&mut db.conn(), "vader", "movies/vader.wav", 2.0, Some(cat.id), None).unwrap();
        let conf: Config = test_config(&db.uri, sound_dir.clone(), 1, "test/queue");
        let originals = originals_dir(&conf);
        let figment = rocket::Config::figment()
            .merge(("databases.soundshouter.url", db.uri.as_str()))
            .merge(("log_level", "off"));
        let client = Client::tracked(crate::api::build_rocket(figment, conf)).unwrap();
        Env { _db: db, client, sound_dir, originals, id: s.id }
    }

    fn admin() -> Header<'static> { Header::new(crate::uploads::ADMIN_HEADER, TEST_ADMIN_SECRET) }

    fn names(c: &Client, uri: &str) -> Vec<String> {
        let v: Value = c.get(uri.to_string()).dispatch().into_json().unwrap();
        v.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_string()).collect()
    }

    fn wav(seconds: f32) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.wav");
        write_wav(&p, seconds, 8000);
        fs::read(p).unwrap()
    }

    fn upload_audio(e: &Env, bytes: &[u8]) -> (Status, Value) {
        let boundary = "----trimTEST";
        let mut body = format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"x.wav\"\r\nContent-Type: audio/wav\r\n\r\n").into_bytes();
        body.extend_from_slice(bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let r = e.client.post(format!("/api/v1/admin/sounds/{}/audio", e.id)).header(admin())
            .header(ContentType::new("multipart", "form-data").with_params(("boundary", boundary))).body(body).dispatch();
        let st = r.status();
        (st, r.into_json().unwrap_or(Value::Null))
    }

    #[test]
    fn admin_endpoints_need_the_secret() {
        let e = env();
        for (m, uri) in [("get", "/api/v1/admin/sounds".to_string()), ("post", format!("/api/v1/admin/sounds/{}/hide", e.id)),
                         ("post", format!("/api/v1/admin/sounds/{}/restore", e.id)), ("get", format!("/api/v1/admin/sounds/{}/audio", e.id))] {
            let r = if m == "get" { e.client.get(uri.clone()).dispatch() } else { e.client.post(uri.clone()).dispatch() };
            assert_eq!(r.status(), Status::Unauthorized, "{}", uri);
        }
        assert_eq!(e.client.delete(format!("/api/v1/admin/sounds/{}", e.id)).dispatch().status(), Status::Unauthorized);
    }

    #[test]
    fn withdraw_hides_and_blocks_playing_restore_brings_it_back() {
        let e = env();
        let mut changes = e.client.rocket().state::<Events>().unwrap().subscribe_changes();
        assert_eq!(names(&e.client, "/api/v1/sounds"), ["vader"]);
        let r = e.client.post(format!("/api/v1/admin/sounds/{}/hide", e.id)).header(admin()).dispatch();
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.into_json::<Value>().unwrap()["hidden"], true);
        assert_eq!(changes.try_recv().unwrap().change, "hidden");
        assert!(names(&e.client, "/api/v1/sounds").is_empty());
        // not playable (checked before the queue, which is not reachable here)
        assert_eq!(e.client.post(format!("/api/v1/play/{}", e.id)).dispatch().status(), Status::NotFound);
        assert_eq!(e.client.post(format!("/api/v1/treff/play/{}", e.id)).dispatch().status(), Status::Forbidden);
        // the admin still sees it, the file is still there
        let page: Value = e.client.get("/api/v1/admin/sounds?q=VAD").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(page["total"], 1);
        assert_eq!(page["items"][0]["hidden"], true);
        assert!(e.sound_dir.join("movies/vader.wav").exists());

        assert_eq!(e.client.post(format!("/api/v1/admin/sounds/{}/show", e.id)).header(admin()).dispatch().status(), Status::Ok);
        assert_eq!(names(&e.client, "/api/v1/sounds"), ["vader"]);
        assert_eq!(e.client.post(format!("/api/v1/play/{}", e.id)).dispatch().status(), Status::ServiceUnavailable, "playable again (queue down)");
    }

    #[test]
    fn list_filters_and_pages() {
        let e = env();
        let page: Value = e.client.get("/api/v1/admin/sounds?q=nix").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(page["total"], 0);
        let page: Value = e.client.get("/api/v1/admin/sounds?category=999").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(page["total"], 0);
        let page: Value = e.client.get("/api/v1/admin/sounds?limit=1&skip=1").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(page["total"], 1);
        assert!(page["items"].as_array().unwrap().is_empty());
        assert!(page["items"].get(0).is_none());
    }

    #[test]
    fn trim_replaces_file_and_duration_keeps_original_and_restores_it() {
        let e = env();
        let (st, v) = upload_audio(&e, &wav(1.0));
        assert_eq!(st, Status::Ok, "{v}");
        assert!((v["duration"].as_f64().unwrap() - 1.0).abs() < 0.01);
        assert_eq!(v["has_original"], true);
        assert!((crate::uploads::audio_duration(&e.sound_dir.join("movies/vader.wav")).unwrap() - 1.0).abs() < 0.01);
        let kept: Vec<_> = fs::read_dir(&e.originals).unwrap().collect();
        assert_eq!(kept.len(), 1);
        // a second trim keeps the first original
        let (_, v) = upload_audio(&e, &wav(0.5));
        assert!((v["duration"].as_f64().unwrap() - 0.5).abs() < 0.01);
        assert_eq!(fs::read_dir(&e.originals).unwrap().count(), 1);
        // garbage is refused, the sound stays as it is
        let (st, _) = upload_audio(&e, b"kein audio");
        assert_eq!(st, Status::UnprocessableEntity);
        // restore the 2 s original
        let r = e.client.post(format!("/api/v1/admin/sounds/{}/restore", e.id)).header(admin()).dispatch();
        assert_eq!(r.status(), Status::Ok);
        let v: Value = r.into_json().unwrap();
        assert!((v["duration"].as_f64().unwrap() - 2.0).abs() < 0.01);
        assert_eq!(v["has_original"], false);
        assert!((crate::uploads::audio_duration(&e.sound_dir.join("movies/vader.wav")).unwrap() - 2.0).abs() < 0.01);
        assert_eq!(e.client.post(format!("/api/v1/admin/sounds/{}/restore", e.id)).header(admin()).dispatch().status(), Status::NotFound);
    }

    #[test]
    fn rename_recategorize_and_delete() {
        let e = env();
        let r = e.client.patch(format!("/api/v1/admin/sounds/{}", e.id)).header(admin()).header(ContentType::JSON)
            .body(r#"{"name":"Darth","category":"Sci-Fi","subcategory":"StarWars"}"#).dispatch();
        assert_eq!(r.status(), Status::Ok);
        let cats: Value = e.client.get("/api/v1/categories").dispatch().into_json().unwrap();
        assert!(cats.as_array().unwrap().iter().any(|c| c["name"] == "Sci-Fi"));
        assert_eq!(names(&e.client, "/api/v1/sounds"), ["Darth"]);
        let r = e.client.patch(format!("/api/v1/admin/sounds/{}", e.id)).header(admin()).header(ContentType::JSON)
            .body(r#"{"name":""}"#).dispatch();
        assert_eq!(r.status(), Status::UnprocessableEntity);
        assert_eq!(e.client.delete(format!("/api/v1/admin/sounds/{}", e.id)).header(admin()).dispatch().status(), Status::NoContent);
        assert!(names(&e.client, "/api/v1/sounds").is_empty());
        assert!(!e.sound_dir.join("movies/vader.wav").exists());
        assert_eq!(e.client.delete(format!("/api/v1/admin/sounds/{}", e.id)).header(admin()).dispatch().status(), Status::NotFound);
    }
}

