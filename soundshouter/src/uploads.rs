//! Uploading sounds through the web app and approving them as admin.
//!
//! An upload is stored in the `upload` table and its file in the uploads folder
//! (`Config::upload_dir`). It is not a sound yet: it does not show up in `/sounds`
//! and cannot be played. An admin (identified by the shared secret from
//! `config.toml`) approves it, which creates category/subcategory, moves the file
//! into the sound folder and inserts the sound; or rejects it, which deletes the file.
//!
//! Every upload gets a random token that is returned only to the uploading browser.
//! With it, `POST /uploads/status` tells the browser what became of its uploads
//! ("Meine Uploads"). Decided uploads stay as small rows (status, sound id) for that.

use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};

use diesel::prelude::*;
use log::{error, info};
use rocket::form::{Form, FromForm};
use rocket::fs::{NamedFile, TempFile};
use rocket::http::{ContentType, Status};
use rocket::request::{FromRequest, Outcome, Request};
use rocket::serde::json::Json;
use rocket::serde::{Deserialize, Serialize};
use rocket::{delete, get, post, State};
use utoipa::ToSchema;

use crate::config::Config;
use crate::db::models::{NewUpload, Sound, Upload};
use crate::db::Db;

/// Header that carries the admin secret.
pub const ADMIN_HEADER: &str = "X-Admin-Secret";
/// Maximum length of names (matches the VARCHAR(50) columns).
const MAX_NAME: usize = 50;

// ---------------------------------------------------------------------------
// errors

#[derive(Debug, PartialEq)]
pub enum UploadError {
    Invalid(String),
    TooLarge(String),
    TooMany,
    /// too many uploads are waiting for approval
    Full,
    Conflict(String),
    NotFound,
    Internal(String),
}

impl<'r> rocket::response::Responder<'r, 'static> for UploadError {
    fn respond_to(self, req: &'r Request<'_>) -> rocket::response::Result<'static> {
        let (status, msg) = match self {
            UploadError::Invalid(m) => (Status::UnprocessableEntity, m),
            UploadError::TooLarge(m) => (Status::PayloadTooLarge, m),
            UploadError::NotFound => (Status::NotFound, "upload not found".to_string()),
            UploadError::Conflict(m) => (Status::Conflict, m),
            UploadError::Full => (Status::TooManyRequests, "Es warten schon zu viele Uploads auf Freigabe. Versuch es später noch einmal.".to_string()),
            UploadError::TooMany => (Status::TooManyRequests, "zu viele Anfragen, bitte kurz warten".to_string()),
            UploadError::Internal(m) => {
                error!("upload: {}", m);
                (Status::InternalServerError, "internal error".to_string())
            }
        };
        rocket::response::Response::build_from(
            Json(serde_json::json!({ "error": msg })).respond_to(req)?)
            .status(status)
            .ok()
    }
}

// ---------------------------------------------------------------------------
// admin authentication

/// Request guard: the request carries the configured admin secret.
/// 403 if admin functions are disabled (no secret configured), 401 otherwise.
pub struct Admin;

/// Compares in time independent of where the first difference is.
pub fn secrets_match(given: &str, expected: &str) -> bool {
    let (a, b) = (given.as_bytes(), expected.as_bytes());
    let mut diff = (a.len() ^ b.len()) as u8 | ((a.len() ^ b.len()) >> 8) as u8;
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0xff);
    }
    diff == 0 && a.len() == b.len()
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for Admin {
    type Error = &'static str;

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let Some(config) = req.rocket().state::<Config>() else {
            return Outcome::Error((Status::InternalServerError, "no config"));
        };
        let Some(secret) = config.admin_secret() else {
            return Outcome::Error((Status::Forbidden, "admin functions are disabled"));
        };
        // guessing the secret: after a few wrong ones the address has to wait
        let throttle = req.rocket().state::<crate::control::AdminThrottle>();
        let ip = req.client_ip().unwrap_or(std::net::IpAddr::from([0, 0, 0, 0]));
        let now = std::time::Instant::now();
        if throttle.is_some_and(|t| t.locked(ip, now).is_some()) {
            return Outcome::Error((Status::TooManyRequests, "too many wrong admin secrets"));
        }
        match req.headers().get_one(ADMIN_HEADER) {
            Some(given) if secrets_match(given, secret) => {
                if let Some(t) = throttle { t.succeeded(ip); }
                Outcome::Success(Admin)
            }
            Some(_) => {
                if let Some(t) = throttle { t.failed(ip, now); }
                Outcome::Error((Status::Unauthorized, "wrong admin secret"))
            }
            None => Outcome::Error((Status::Unauthorized, "wrong admin secret")),
        }
    }
}

// ---------------------------------------------------------------------------
// validation helpers

/// Trims and checks a user supplied name; None for an empty optional value.
pub fn clean_name(value: &str, what: &str, required: bool) -> Result<Option<String>, UploadError> {
    let v = value.trim();
    if v.is_empty() {
        return if required { Err(UploadError::Invalid(format!("{} fehlt", what))) } else { Ok(None) };
    }
    if v.chars().count() > MAX_NAME {
        return Err(UploadError::Invalid(format!("{} ist zu lang (max. {} Zeichen)", what, MAX_NAME)));
    }
    if v.chars().any(|c| c.is_control()) {
        return Err(UploadError::Invalid(format!("{} enthält Steuerzeichen", what)));
    }
    Ok(Some(v.to_string()))
}

/// A safe file/folder name: letters (incl. umlauts), digits, `-` and `_`.
pub fn slug(value: &str) -> String {
    let s: String = value.trim().chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
        .collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "sound".to_string() } else { s.chars().take(MAX_NAME).collect() }
}

/// Longest duration that is measured by counting samples (longer files report this).
const MAX_COUNTED_SECONDS: usize = 3600;

/// Decodes the whole file; returns its length in seconds. Err if it is not audio.
pub fn audio_duration(path: &Path) -> Result<f32, String> {
    use rodio::Source;
    let file = fs::File::open(path).map_err(|e| e.to_string())?;
    let decoder = rodio::Decoder::new(BufReader::new(file)).map_err(|e| e.to_string())?;
    if let Some(d) = decoder.total_duration() {
        return Ok(d.as_secs_f32());
    }
    let (rate, channels) = (decoder.sample_rate().get() as f32, decoder.channels().get() as f32);
    // files without a known length are counted, but not forever: a small file can
    // decode to hours of audio
    let cap = (rate * channels) as usize * MAX_COUNTED_SECONDS;
    let samples = decoder.take(cap).count() as f32;
    Ok(samples / rate / channels)
}

fn extension_for(content_type: Option<&ContentType>) -> &'static str {
    match content_type.map(|c| c.sub().as_str().to_ascii_lowercase()) {
        Some(s) if s == "mpeg" || s == "mp3" => "mp3",
        Some(s) if s == "ogg" || s == "vorbis" => "ogg",
        Some(s) if s == "flac" || s == "x-flac" => "flac",
        _ => "wav",
    }
}

// ---------------------------------------------------------------------------
// public endpoint: upload

#[derive(FromForm)]
pub struct UploadForm<'r> {
    pub file: TempFile<'r>,
    pub name: String,
    pub category: String,
    pub subcategory: Option<String>,
}

/// Request body of `POST /api/v1/uploads` (multipart/form-data).
#[derive(ToSchema)]
#[allow(dead_code)]
pub struct UploadFormDoc {
    /// the (already trimmed) sound snippet; WAV from the web app, mp3/ogg/flac also work
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// display name, max. 50 characters
    name: String,
    /// existing or new category, max. 50 characters
    category: String,
    /// optional existing or new subcategory
    subcategory: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/uploads",
    request_body(content = UploadFormDoc, content_type = "multipart/form-data"),
    responses(
        (status = 201, description = "Upload stored, waits for approval by an admin; `token` asks for its status later", body = UploadCreated),
        (status = 413, description = "File or snippet too large / too long"),
        (status = 429, description = "Too many uploads from this client, or too many uploads are waiting for approval"),
        (status = 422, description = "Not an audio file or invalid name/category")
    )
)]
#[post("/uploads", data = "<form>")]
pub async fn create_upload(db: Db, config: &State<Config>, nick: crate::leaderboard::Nick,
                           limiter: &State<crate::leaderboard::Limiter>, ip: Option<std::net::IpAddr>,
                           events: &State<crate::events::Events>, mut form: Form<UploadForm<'_>>)
    -> Result<(Status, Json<UploadCreated>), UploadError>
{
    let name = clean_name(&form.name, "Name", true)?.unwrap();
    let category = clean_name(&form.category, "Kategorie", true)?.unwrap();
    let subcategory = clean_name(form.subcategory.as_deref().unwrap_or(""), "Unterkategorie", false)?;

    let limits = config.upload_limits();
    let size = form.file.len();
    if size == 0 {
        return Err(UploadError::Invalid("Datei ist leer".to_string()));
    }
    if size > limits.max_bytes {
        return Err(UploadError::TooLarge(format!("Datei ist größer als {} Bytes", limits.max_bytes)));
    }

    // abuse protection: one upload per client every few seconds, and a cap on what waits
    let abuse = config.limits();
    if !limiter.allow(ip, "upload", std::time::Duration::from_secs(abuse.upload_interval_secs), std::time::Instant::now()) {
        return Err(UploadError::TooMany);
    }
    if abuse.max_pending_uploads > 0 {
        let waiting: i64 = db.run(|c| {
            use crate::db::schema::upload::dsl::*;
            upload.filter(status.eq(PENDING)).count().get_result(c)
        }).await.map_err(|e| UploadError::Internal(e.to_string()))?;
        if waiting >= abuse.max_pending_uploads as i64 {
            return Err(UploadError::Full);
        }
    }

    // the server chooses the file name; nothing from the client ends up in a path
    let dir = config.upload_dir();
    fs::create_dir_all(&dir).map_err(|e| UploadError::Internal(e.to_string()))?;
    let file_name = format!("upload-{:016x}.{}", rand::random::<u64>(), extension_for(form.file.content_type()));
    let path = dir.join(&file_name);
    form.file.move_copy_to(&path).await.map_err(|e| UploadError::Internal(e.to_string()))?;

    let check = {
        let path = path.clone();
        // a decoder that panics on a broken file counts as "not audio"
        rocket::tokio::task::spawn_blocking(move || audio_duration(&path)).await
            .unwrap_or_else(|e| Err(e.to_string()))
    };
    let duration = match check {
        Ok(d) if d > 0.0 => d,
        Ok(_) | Err(_) => {
            let _ = fs::remove_file(&path);
            return Err(UploadError::Invalid("Datei ist keine lesbare Audiodatei".to_string()));
        }
    };
    if duration > limits.max_seconds + 0.05 {
        let _ = fs::remove_file(&path);
        return Err(UploadError::TooLarge(format!("Ausschnitt ist länger als {} s", limits.max_seconds)));
    }

    let token = new_token();
    let new = NewUpload { name, category, subcategory, file: file_name, duration, size: size as i32, uploader: nick.0, token: Some(token.clone()) };
    let res = db.run(move |c| {
        use crate::db::schema::upload::dsl::*;
        diesel::insert_into(upload).values(&new).returning(Upload::as_returning()).get_result(c)
    }).await;
    match res {
        Ok(u) => {
            info!("new upload {} ({}) waits for approval", u.id, u.name);
            notify_pending(&db, events, true).await;
            Ok((Status::Created, Json(UploadCreated { upload: u, token })))
        }
        Err(e) => {
            let _ = fs::remove_file(&path);
            Err(UploadError::Internal(e.to_string()))
        }
    }
}

/// Tells the browsers how many uploads wait (SSE `uploads`); admins get a notice.
/// Only the number goes out, no names: everybody can listen to the event stream.
async fn notify_pending(db: &Db, events: &crate::events::Events, new: bool) {
    let waiting: Result<i64, _> = db.run(|c| {
        use crate::db::schema::upload::dsl::*;
        upload.filter(status.eq(PENDING)).count().get_result(c)
    }).await;
    if let Ok(n) = waiting { events.uploads(n, new); }
}

// ---------------------------------------------------------------------------
// admin endpoints

async fn load_upload(db: &Db, upload_id: i32) -> Result<Upload, UploadError> {
    db.run(move |c| {
        use crate::db::schema::upload::dsl::*;
        upload.filter(id.eq(upload_id)).filter(status.eq(PENDING)).select(Upload::as_select()).first(c).optional()
    }).await
        .map_err(|e| UploadError::Internal(e.to_string()))?
        .ok_or(UploadError::NotFound)
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/check",
    responses((status = 204, description = "Secret is valid"), (status = 401, description = "Wrong secret"),
              (status = 403, description = "Admin functions disabled (no secret configured)")),
    security(("admin_secret" = []))
)]
#[get("/admin/check")]
pub fn admin_check(_admin: Admin) -> Status {
    Status::NoContent
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/uploads",
    responses((status = 200, description = "Uploads waiting for approval, oldest first", body = [Upload]),
              (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[get("/admin/uploads")]
pub async fn list_uploads(_admin: Admin, db: Db) -> Result<Json<Vec<Upload>>, UploadError> {
    db.run(|c| {
        use crate::db::schema::upload::dsl::*;
        upload.filter(status.eq(PENDING)).order(id.asc()).select(Upload::as_select()).load(c)
    }).await
        .map(Json)
        .map_err(|e| UploadError::Internal(e.to_string()))
}

#[utoipa::path(
    get,
    path = "/api/v1/admin/uploads/{id}/audio",
    params(("id" = i32, Path, description = "upload id")),
    responses((status = 200, description = "The uploaded audio file"), (status = 404, description = "Unknown upload")),
    security(("admin_secret" = []))
)]
#[get("/admin/uploads/<upload_id>/audio")]
pub async fn upload_audio(_admin: Admin, db: Db, config: &State<Config>, upload_id: i32) -> Result<NamedFile, UploadError> {
    let u = load_upload(&db, upload_id).await?;
    NamedFile::open(config.upload_dir().join(&u.file)).await.map_err(|_| UploadError::NotFound)
}

/// Optional changes an admin can make while approving.
#[derive(Deserialize, ToSchema, Default)]
pub struct ApproveRequest {
    pub name: Option<String>,
    pub category: Option<String>,
    pub subcategory: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/admin/uploads/{id}/approve",
    params(("id" = i32, Path, description = "upload id")),
    request_body(content = Option<ApproveRequest>, description = "optional corrections of name/category"),
    responses((status = 200, description = "Approved: the new sound", body = Sound),
              (status = 404, description = "Unknown upload"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[post("/admin/uploads/<upload_id>/approve", data = "<changes>")]
pub async fn approve_upload(_admin: Admin, db: Db, config: &State<Config>, upload_id: i32, events: &State<crate::events::Events>,
                            changes: Option<Json<ApproveRequest>>) -> Result<Json<Sound>, UploadError> {
    let u = load_upload(&db, upload_id).await?;
    let changes = changes.map(|c| c.into_inner()).unwrap_or_default();
    let name = match &changes.name { Some(n) => clean_name(n, "Name", true)?.unwrap(), None => u.name.clone() };
    let category = match &changes.category { Some(n) => clean_name(n, "Kategorie", true)?.unwrap(), None => u.category.clone() };
    let subcategory = match &changes.subcategory { Some(n) => clean_name(n, "Unterkategorie", false)?, None => u.subcategory.clone() };

    let sound_dir = config.general.sound_file_path.clone();
    let source = config.upload_dir().join(&u.file);
    let ext = Path::new(&u.file).extension().and_then(|e| e.to_str()).unwrap_or("wav").to_string();

    let sound = db.run(move |c| approve(c, &u, &name, &category, subcategory.as_deref(), &source, &sound_dir, &ext)).await?;
    info!("upload {} approved as sound {}", upload_id, sound.id);
    notify_pending(&db, events, false).await;
    Ok(Json(sound))
}

/// Creates category/subcategory, moves the file and inserts the sound, in one transaction.
fn approve(c: &mut SqliteConnection, u: &Upload, name: &str, category: &str, subcategory: Option<&str>,
           source: &Path, sound_dir: &Path, ext: &str) -> Result<Sound, UploadError> {
    use crate::db::{get_or_create_category, get_or_create_sound, get_or_create_subcategory};
    let internal = |e: diesel::result::Error| UploadError::Internal(e.to_string());

    c.transaction(|c| {
        let cat = get_or_create_category(c, category)?;
        let sub = match subcategory { Some(s) => Some(get_or_create_subcategory(c, s, cat.id)?), None => None };

        let mut rel = PathBuf::from(slug(category));
        if let Some(s) = subcategory { rel.push(slug(s)); }
        rel.push(format!("{}-u{}.{}", slug(name), u.id, ext));
        let target = sound_dir.join(&rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| diesel::result::Error::QueryBuilderError(e.into()))?;
        }
        // copy first, delete the upload only after the database commit succeeded
        fs::copy(source, &target).map_err(|e| diesel::result::Error::QueryBuilderError(e.into()))?;

        let res = (|| {
            let sound = get_or_create_sound(c, name, rel.to_str().unwrap_or_default(), u.duration,
                                            Some(cat.id), sub.as_ref().map(|s| s.id))?;
            {
                // keep a small row so the uploader can see the result ("Meine Uploads")
                use crate::db::schema::upload::dsl as up;
                diesel::update(up::upload.filter(up::id.eq(u.id)))
                    .set((up::status.eq(APPROVED), up::sound_id.eq(Some(sound.id)), up::name.eq(name),
                          up::category.eq(category), up::subcategory.eq(subcategory),
                          up::decided_at.eq(diesel::dsl::sql::<diesel::sql_types::Nullable<diesel::sql_types::Text>>("CURRENT_TIMESTAMP"))))
                    .execute(c)?;
            }
            Ok::<Sound, diesel::result::Error>(sound)
        })();
        if res.is_err() {
            let _ = fs::remove_file(&target);
        }
        res
    }).map_err(internal).inspect(|_| {
        let _ = fs::remove_file(source);
    })
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/uploads/{id}",
    params(("id" = i32, Path, description = "upload id")),
    responses((status = 204, description = "Rejected: file deleted, the status stays for the uploader"),
              (status = 404, description = "Unknown upload"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[delete("/admin/uploads/<upload_id>")]
pub async fn reject_upload(_admin: Admin, db: Db, config: &State<Config>, upload_id: i32, events: &State<crate::events::Events>) -> Result<Status, UploadError> {
    let u = load_upload(&db, upload_id).await?;
    db.run(move |c| {
        // the file goes, a small row stays so the uploader sees "abgelehnt"
        use crate::db::schema::upload::dsl::*;
        diesel::update(upload.filter(id.eq(upload_id)))
            .set((status.eq(REJECTED), decided_at.eq(diesel::dsl::sql::<diesel::sql_types::Nullable<diesel::sql_types::Text>>("CURRENT_TIMESTAMP"))))
            .execute(c)
    }).await.map_err(|e| UploadError::Internal(e.to_string()))?;
    let _ = fs::remove_file(config.upload_dir().join(&u.file));
    info!("upload {} rejected", upload_id);
    notify_pending(&db, events, false).await;
    Ok(Status::NoContent)
}

// ---------------------------------------------------------------------------
// status for the uploader ("Meine Uploads")

pub const PENDING: &str = "pending";
pub const APPROVED: &str = "approved";
pub const REJECTED: &str = "rejected";
/// at most this many tokens per status request
pub const MAX_TOKENS: usize = 200;

/// 128 random bits as 32 hex characters
fn new_token() -> String {
    format!("{:032x}", rand::random::<u128>())
}

fn is_token(t: &str) -> bool {
    t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

/// Response of `POST /uploads`: the upload and its token (only returned here).
#[derive(Serialize, ToSchema)]
pub struct UploadCreated {
    #[serde(flatten)]
    pub upload: Upload,
    pub token: String,
}

#[derive(Deserialize, ToSchema)]
pub struct StatusRequest {
    /// tokens from `POST /uploads`, at most 200
    pub tokens: Vec<String>,
}

#[derive(Serialize, ToSchema, Debug, PartialEq)]
pub struct UploadStatus {
    /// pending, approved, withdrawn, rejected or unknown
    pub status: String,
    /// the sound, once approved
    pub sound_id: Option<i32>,
    /// name/category as approved (an admin may have corrected them)
    pub name: Option<String>,
    pub category: Option<String>,
    pub subcategory: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/uploads/status",
    request_body = StatusRequest,
    responses((status = 200, description = "Status per token (unknown for tokens the server does not know)",
               body = HashMap<String, UploadStatus>),
              (status = 422, description = "More than 200 tokens"), (status = 429, description = "Too many requests"))
)]
#[post("/uploads/status", data = "<req>")]
pub async fn upload_status(db: Db, limiter: &State<crate::leaderboard::Limiter>, ip: Option<std::net::IpAddr>,
                           req: Json<StatusRequest>) -> Result<Json<std::collections::HashMap<String, UploadStatus>>, UploadError> {
    if req.tokens.len() > MAX_TOKENS {
        return Err(UploadError::Invalid(format!("höchstens {} Tokens", MAX_TOKENS)));
    }
    if !limiter.allow(ip, "upload-status", std::time::Duration::from_millis(300), std::time::Instant::now()) {
        return Err(UploadError::TooMany);
    }
    let valid: Vec<String> = req.tokens.iter().filter(|t| is_token(t)).cloned().collect();
    let (found, hidden_ids): (Vec<Upload>, Vec<i32>) = db.run(move |c| {
        use crate::db::schema::upload::dsl::*;
        let found: Vec<Upload> = upload.filter(token.eq_any(valid)).select(Upload::as_select()).load(c)?;
        let ids: Vec<i32> = found.iter().filter_map(|u| u.sound_id).collect();
        use crate::db::schema::sound::dsl as sd;
        let hidden_ids: Vec<i32> = sd::sound.filter(sd::id.eq_any(ids)).filter(sd::hidden.eq(true)).select(sd::id).load(c)?;
        Ok::<_, diesel::result::Error>((found, hidden_ids))
    }).await.map_err(|e| UploadError::Internal(e.to_string()))?;
    let mut out = std::collections::HashMap::new();
    for t in &req.tokens {
        let st = match found.iter().find(|u| u.token.as_deref() == Some(t.as_str())) {
            Some(u) => UploadStatus {
                // approved, but withdrawn by an admin later
                status: if u.sound_id.is_some_and(|s| hidden_ids.contains(&s)) { "withdrawn".into() } else { u.status.clone() },
                sound_id: u.sound_id, name: Some(u.name.clone()),
                                      category: Some(u.category.clone()), subcategory: u.subcategory.clone() },
            None => UploadStatus { status: "unknown".into(), sound_id: None, name: None, category: None, subcategory: None },
        };
        out.insert(t.clone(), st);
    }
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Admin as AdminConf, UploadLimits};
    use crate::test_util::{test_config, write_wav, TestDb, TEST_ADMIN_SECRET};
    use rocket::http::{ContentType, Header, Status};
    use rocket::local::blocking::Client;
    use serde_json::Value;

    struct Env {
        db: TestDb,
        client: Client,
        sound_dir: PathBuf,
        upload_dir: PathBuf,
    }

    fn env_with(f: impl FnOnce(&mut Config)) -> Env {
        let db = TestDb::new();
        let sound_dir = db.dir.path().join("data/sounds");
        let mut conf = test_config(&db.uri, sound_dir.clone(), 1, "test/queue");
        f(&mut conf);
        let upload_dir = conf.upload_dir();
        let figment = rocket::Config::figment()
            .merge(("databases.soundshouter.url", db.uri.as_str()))
            .merge(("log_level", "off"));
        let client = Client::tracked(crate::api::build_rocket(figment, conf)).unwrap();
        Env { db, client, sound_dir, upload_dir }
    }

    fn env() -> Env { env_with(|_| {}) }

    fn wav_bytes(seconds: f32) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.wav");
        write_wav(&p, seconds, 8000);
        fs::read(p).unwrap()
    }

    /// multipart/form-data body with a file part and text fields
    fn multipart(file: &[u8], fields: &[(&str, &str)]) -> (ContentType, Vec<u8>) {
        let boundary = "----soundshouterTEST";
        let mut body = Vec::new();
        for (k, v) in fields {
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n").as_bytes());
        }
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"../../etc/passwd.wav\"\r\nContent-Type: audio/wav\r\n\r\n").as_bytes());
        body.extend_from_slice(file);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        (ContentType::new("multipart", "form-data").with_params(("boundary", boundary)), body)
    }

    fn upload(e: &Env, file: &[u8], fields: &[(&str, &str)]) -> (Status, Value) {
        let (ct, body) = multipart(file, fields);
        let r = e.client.post("/api/v1/uploads").header(ct).body(body).dispatch();
        let status = r.status();
        (status, r.into_json().unwrap_or(Value::Null))
    }

    fn admin(secret: &str) -> Header<'static> {
        Header::new(ADMIN_HEADER, secret.to_string())
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = walk(dir).into_iter()
            .map(|p| p.strip_prefix(dir).unwrap().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() { out.extend(walk(&p)); } else { out.push(p); }
            }
        }
        out
    }

    // --- helpers -----------------------------------------------------------

    #[test]
    fn secret_comparison() {
        assert!(secrets_match("abc", "abc"));
        assert!(!secrets_match("abd", "abc"));
        assert!(!secrets_match("ab", "abc"));
        assert!(!secrets_match("abcd", "abc"));
        assert!(!secrets_match("", "abc"));
    }

    #[test]
    fn names_are_trimmed_and_checked() {
        assert_eq!(clean_name("  Vader  ", "Name", true), Ok(Some("Vader".into())));
        assert_eq!(clean_name("  ", "Unterkategorie", false), Ok(None));
        assert!(matches!(clean_name("", "Name", true), Err(UploadError::Invalid(_))));
        assert!(matches!(clean_name(&"x".repeat(51), "Name", true), Err(UploadError::Invalid(_))));
        assert!(clean_name(&"ä".repeat(50), "Name", true).is_ok(), "limit counts characters, not bytes");
        assert!(matches!(clean_name("a\nb", "Name", true), Err(UploadError::Invalid(_))));
    }

    #[test]
    fn slugs_are_safe_path_parts() {
        assert_eq!(slug("Darth Vader: NO!"), "Darth-Vader-NO");
        assert_eq!(slug("../../etc/passwd"), "etc-passwd");
        assert_eq!(slug("Größe_über"), "Größe_über");
        assert_eq!(slug("///"), "sound");
    }

    #[test]
    fn audio_duration_checks_decodability() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("a.wav");
        write_wav(&wav, 0.5, 8000);
        assert!((audio_duration(&wav).unwrap() - 0.5).abs() < 0.01);
        let txt = dir.path().join("a.txt");
        fs::write(&txt, "not audio").unwrap();
        assert!(audio_duration(&txt).is_err());
    }

    // --- upload ------------------------------------------------------------

    #[test]
    fn upload_is_stored_but_not_a_sound_yet() {
        let e = env();
        let (status, body) = upload(&e, &wav_bytes(1.5), &[("name", " Vader "), ("category", "Movies"), ("subcategory", "StarWars")]);
        assert_eq!(status, Status::Created, "{body}");
        assert_eq!(body["name"], "Vader");
        assert_eq!(body["category"], "Movies");
        assert_eq!(body["subcategory"], "StarWars");
        assert!((body["duration"].as_f64().unwrap() - 1.5).abs() < 0.01);
        assert!(body.get("file").is_none(), "server file name is not exposed");

        // file stored under a server chosen name, client file name ignored
        let files = files_in(&e.upload_dir);
        assert_eq!(files.len(), 1);
        assert!(files[0].starts_with("upload-") && files[0].ends_with(".wav"), "{files:?}");

        // not visible or playable as sound, no category created yet
        let r = e.client.get("/api/v1/sounds").dispatch();
        assert_eq!(r.into_json::<Value>().unwrap(), serde_json::json!([]));
        let r = e.client.get("/api/v1/categories").dispatch();
        assert_eq!(r.into_json::<Value>().unwrap(), serde_json::json!([]));
    }

    #[test]
    fn upload_without_subcategory() {
        let e = env();
        let (status, body) = upload(&e, &wav_bytes(0.5), &[("name", "coin"), ("category", "Games"), ("subcategory", "")]);
        assert_eq!(status, Status::Created);
        assert!(body["subcategory"].is_null());
    }

    #[test]
    fn non_audio_is_rejected_and_not_kept() {
        let e = env();
        let (status, body) = upload(&e, b"this is not audio", &[("name", "x"), ("category", "Games")]);
        assert_eq!(status, Status::UnprocessableEntity);
        assert!(body["error"].as_str().unwrap().contains("Audio"));
        assert!(files_in(&e.upload_dir).is_empty());
    }

    #[test]
    fn invalid_names_are_rejected() {
        let e = env();
        let wav = wav_bytes(0.2);
        assert_eq!(upload(&e, &wav, &[("name", " "), ("category", "Games")]).0, Status::UnprocessableEntity);
        assert_eq!(upload(&e, &wav, &[("name", "x"), ("category", "")]).0, Status::UnprocessableEntity);
        let long = "x".repeat(51);
        assert_eq!(upload(&e, &wav, &[("name", &long), ("category", "Games")]).0, Status::UnprocessableEntity);
        assert!(files_in(&e.upload_dir).is_empty());
    }

    #[test]
    fn too_long_snippet_is_rejected() {
        let e = env_with(|c| c.upload = Some(UploadLimits { max_seconds: 1.0, max_bytes: 10 * 1024 * 1024 }));
        let (status, _) = upload(&e, &wav_bytes(1.5), &[("name", "x"), ("category", "Games")]);
        assert_eq!(status, Status::PayloadTooLarge);
        assert!(files_in(&e.upload_dir).is_empty());
        assert_eq!(upload(&e, &wav_bytes(1.0), &[("name", "x"), ("category", "Games")]).0, Status::Created);
    }

    #[test]
    fn too_large_file_is_rejected() {
        let e = env_with(|c| c.upload = Some(UploadLimits { max_seconds: 30.0, max_bytes: 4000 }));
        let (status, _) = upload(&e, &wav_bytes(1.0), &[("name", "x"), ("category", "Games")]); // 16 kB
        assert!(status == Status::PayloadTooLarge, "{status}");
        assert!(files_in(&e.upload_dir).is_empty());
    }

    // --- admin authentication ---------------------------------------------

    #[test]
    fn admin_endpoints_need_the_secret() {
        let e = env();
        assert_eq!(e.client.get("/api/v1/admin/check").dispatch().status(), Status::Unauthorized);
        assert_eq!(e.client.get("/api/v1/admin/check").header(admin("wrong")).dispatch().status(), Status::Unauthorized);
        assert_eq!(e.client.get("/api/v1/admin/check").header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NoContent);
        assert_eq!(e.client.get("/api/v1/admin/uploads").dispatch().status(), Status::Unauthorized);
        assert_eq!(e.client.post("/api/v1/admin/uploads/1/approve").dispatch().status(), Status::Unauthorized);
        assert_eq!(e.client.delete("/api/v1/admin/uploads/1").dispatch().status(), Status::Unauthorized);
        assert_eq!(e.client.get("/api/v1/admin/uploads/1/audio").dispatch().status(), Status::Unauthorized);
    }

    #[test]
    fn admin_is_disabled_without_configured_secret() {
        for admin_conf in [None, Some(AdminConf { secret: "  ".into() })] {
            let e = env_with(|c| c.admin = admin_conf.clone());
            for secret in ["", " ", "anything"] {
                let r = e.client.get("/api/v1/admin/check").header(admin(secret)).dispatch();
                assert_eq!(r.status(), Status::Forbidden);
            }
        }
    }

    // --- review ------------------------------------------------------------

    #[test]
    fn admins_are_told_about_waiting_uploads() {
        let e = env();
        let mut rx = e.client.rocket().state::<crate::events::Events>().unwrap().subscribe_uploads();
        let wav = wav_bytes(0.5);
        let (_, a) = upload(&e, &wav, &[("name", "eins"), ("category", "Games")]);
        upload(&e, &wav, &[("name", "zwei"), ("category", "Games")]);
        let got = (rx.try_recv().unwrap(), rx.try_recv().unwrap());
        assert_eq!((got.0.pending, got.0.new, got.1.pending), (1, true, 2));
        let id = a["id"].as_i64().unwrap();
        assert_eq!(e.client.delete(format!("/api/v1/admin/uploads/{}", id)).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NoContent);
        let ev = rx.try_recv().unwrap();
        assert_eq!((ev.pending, ev.new), (1, false));
    }

    #[test]
    fn uploader_sees_the_status_with_its_token_and_rejections_stay_as_tombstone() {
        let e = env();
        let wav = wav_bytes(0.5);
        let (st, a) = upload(&e, &wav, &[("name", "eins"), ("category", "Games")]);
        assert_eq!(st, Status::Created);
        let ta = a["token"].as_str().unwrap().to_string();
        assert!(is_token(&ta), "{}", ta);
        let (_, b) = upload(&e, &wav, &[("name", "zwei"), ("category", "Games")]);
        let tb = b["token"].as_str().unwrap().to_string();
        assert_ne!(ta, tb);
        assert_eq!(a["status"], "pending");

        let list: Value = e.client.get("/api/v1/admin/uploads").header(admin(TEST_ADMIN_SECRET)).dispatch().into_json().unwrap();
        assert!(list[0].get("token").is_none(), "tokens are not shown to anyone else");

        let status = |tokens: Vec<&str>| -> (Status, Value) {
            std::thread::sleep(std::time::Duration::from_millis(350)); // rate limit per client
            let r = e.client.post("/api/v1/uploads/status").header(ContentType::JSON)
                .body(serde_json::json!({ "tokens": tokens }).to_string()).dispatch();
            (r.status(), r.into_json().unwrap_or(Value::Null))
        };
        let (st, s) = status(vec![&ta, &tb, "nope"]);
        assert_eq!(st, Status::Ok);
        assert_eq!(s[&ta]["status"], "pending");
        assert_eq!(s["nope"]["status"], "unknown");

        let id_a = a["id"].as_i64().unwrap();
        let id_b = b["id"].as_i64().unwrap();
        let r = e.client.post(format!("/api/v1/admin/uploads/{id_a}/approve")).header(admin(TEST_ADMIN_SECRET))
            .header(ContentType::JSON).body(r#"{"name":"Eins korrigiert","category":"Movies"}"#).dispatch();
        assert_eq!(r.status(), Status::Ok);
        let sound: Value = r.into_json().unwrap();
        assert_eq!(e.client.delete(format!("/api/v1/admin/uploads/{id_b}")).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NoContent);

        let (_, s) = status(vec![&ta, &tb]);
        assert_eq!(s[&ta]["status"], "approved");
        assert_eq!(s[&ta]["sound_id"], sound["id"]);
        assert_eq!(s[&ta]["name"], "Eins korrigiert");
        assert_eq!(s[&ta]["category"], "Movies");
        assert_eq!(s[&tb]["status"], "rejected");
        // withdrawn by the admin later: the uploader sees it
        let sid = sound["id"].as_i64().unwrap();
        assert_eq!(e.client.post(format!("/api/v1/admin/sounds/{sid}/hide")).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::Ok);
        let (_, s) = status(vec![&ta]);
        assert_eq!(s[&ta]["status"], "withdrawn");
        assert_eq!(e.client.post(format!("/api/v1/admin/sounds/{sid}/show")).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::Ok);
        // the rejected file is gone, the row stays, nothing is left for the admin
        assert!(files_in(&e.upload_dir).is_empty(), "{:?}", files_in(&e.upload_dir));
        let list: Value = e.client.get("/api/v1/admin/uploads").header(admin(TEST_ADMIN_SECRET)).dispatch().into_json().unwrap();
        assert!(list.as_array().unwrap().is_empty());
        assert_eq!(e.client.delete(format!("/api/v1/admin/uploads/{id_b}")).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NotFound);
        assert_eq!(e.client.post(format!("/api/v1/admin/uploads/{id_a}/approve")).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NotFound);

        // limits
        let many: Vec<String> = (0..201).map(|i| format!("{:032x}", i)).collect();
        let (st, _) = status(many.iter().map(|s| s.as_str()).collect());
        assert_eq!(st, Status::UnprocessableEntity);
        let (st, _) = status(vec![&ta]);
        assert_eq!(st, Status::Ok);
        let r = e.client.post("/api/v1/uploads/status").header(ContentType::JSON).body(r#"{"tokens":[]}"#).dispatch();
        assert_eq!(r.status(), Status::TooManyRequests, "right after the previous request");
    }

    #[test]
    fn upload_remembers_the_nickname_of_the_uploader() {
        let e = env();
        let wav = wav_bytes(0.5);
        let (ct, body) = multipart(&wav, &[("name", "mit nick"), ("category", "Games")]);
        let r = e.client.post("/api/v1/uploads").header(ct).header(Header::new("X-Nick", "J%C3%B6rg")).body(body).dispatch();
        assert_eq!(r.status(), Status::Created);
        assert_eq!(r.into_json::<Value>().unwrap()["uploader"], "Jörg");
        let (ct, body) = multipart(&wav, &[("name", "kaputter nick"), ("category", "Games")]);
        let r = e.client.post("/api/v1/uploads").header(ct).header(Header::new("X-Nick", "%3Cb%3E")).body(body).dispatch();
        assert_eq!(r.into_json::<Value>().unwrap()["uploader"], Value::Null, "invalid nicknames are dropped");
        let (_, v) = upload(&e, &wav, &[("name", "ohne"), ("category", "Games")]);
        assert_eq!(v["uploader"], Value::Null);
        let list: Value = e.client.get("/api/v1/admin/uploads").header(admin(TEST_ADMIN_SECRET)).dispatch().into_json().unwrap();
        assert_eq!(list[0]["uploader"], "Jörg");
    }

    #[test]
    fn admin_lists_and_previews_uploads() {
        let e = env();
        let wav = wav_bytes(0.5);
        upload(&e, &wav, &[("name", "one"), ("category", "Games")]);
        upload(&e, &wav, &[("name", "two"), ("category", "Movies")]);
        let r = e.client.get("/api/v1/admin/uploads").header(admin(TEST_ADMIN_SECRET)).dispatch();
        assert_eq!(r.status(), Status::Ok);
        let list: Value = r.into_json().unwrap();
        let names: Vec<&str> = list.as_array().unwrap().iter().map(|u| u["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["one", "two"]);

        let id = list[0]["id"].as_i64().unwrap();
        let r = e.client.get(format!("/api/v1/admin/uploads/{id}/audio")).header(admin(TEST_ADMIN_SECRET)).dispatch();
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.into_bytes().unwrap(), wav);
        assert_eq!(e.client.get("/api/v1/admin/uploads/999/audio").header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NotFound);
    }

    #[test]
    fn approve_creates_category_and_sound_and_moves_file() {
        let e = env();
        let (_, body) = upload(&e, &wav_bytes(0.5), &[("name", "Darth Vader: NO"), ("category", "Movies"), ("subcategory", "Star Wars")]);
        let id = body["id"].as_i64().unwrap();

        let r = e.client.post(format!("/api/v1/admin/uploads/{id}/approve")).header(admin(TEST_ADMIN_SECRET)).dispatch();
        assert_eq!(r.status(), Status::Ok);
        let sound: Value = r.into_json().unwrap();
        assert_eq!(sound["name"], "Darth Vader: NO");

        // category/subcategory created only now
        let cats: Value = e.client.get("/api/v1/categories").dispatch().into_json().unwrap();
        assert_eq!(cats[0]["name"], "Movies");
        assert_eq!(sound["category_id"], cats[0]["id"]);
        let subs: Value = e.client.get("/api/v1/subcategories").dispatch().into_json().unwrap();
        assert_eq!(subs[0]["name"], "Star Wars");

        // visible as sound, file moved into the sound folder, upload gone
        let sounds: Value = e.client.get("/api/v1/sounds").dispatch().into_json().unwrap();
        assert_eq!(sounds.as_array().unwrap().len(), 1);
        assert_eq!(files_in(&e.sound_dir), [format!("Movies/Star-Wars/Darth-Vader-NO-u{id}.wav")]);
        assert!(files_in(&e.upload_dir).is_empty());
        let pending: Value = e.client.get("/api/v1/admin/uploads").header(admin(TEST_ADMIN_SECRET)).dispatch().into_json().unwrap();
        assert_eq!(pending, serde_json::json!([]));

        // the player finds the file via the stored path
        let all = crate::db::load_all_psounds(&e.db.uri).unwrap();
        assert!(e.sound_dir.join(&all[0].path).is_file());
    }

    #[test]
    fn approve_into_existing_category_with_corrections() {
        let e = env();
        let s = e.db.seed(1); // categories Movies, Games
        let (_, body) = upload(&e, &wav_bytes(0.3), &[("name", "typo"), ("category", "Gmaes")]);
        let id = body["id"].as_i64().unwrap();
        let r = e.client.post(format!("/api/v1/admin/uploads/{id}/approve"))
            .header(admin(TEST_ADMIN_SECRET)).header(ContentType::JSON)
            .body(r#"{"name":"coin","category":"Games","subcategory":""}"#).dispatch();
        assert_eq!(r.status(), Status::Ok);
        let sound: Value = r.into_json().unwrap();
        assert_eq!(sound["name"], "coin");
        assert_eq!(sound["category_id"], s.games);
        assert!(sound["subcategory_id"].is_null());
        let cats: Value = e.client.get("/api/v1/categories").dispatch().into_json().unwrap();
        assert_eq!(cats.as_array().unwrap().len(), 2, "no category 'Gmaes' created");
    }

    #[test]
    fn approve_rejects_invalid_corrections() {
        let e = env();
        let (_, body) = upload(&e, &wav_bytes(0.3), &[("name", "x"), ("category", "Games")]);
        let id = body["id"].as_i64().unwrap();
        let r = e.client.post(format!("/api/v1/admin/uploads/{id}/approve"))
            .header(admin(TEST_ADMIN_SECRET)).header(ContentType::JSON).body(r#"{"name":"  "}"#).dispatch();
        assert_eq!(r.status(), Status::UnprocessableEntity);
        assert_eq!(files_in(&e.upload_dir).len(), 1, "upload kept");
    }

    #[test]
    fn reject_deletes_upload_and_file() {
        let e = env();
        let (_, body) = upload(&e, &wav_bytes(0.3), &[("name", "x"), ("category", "Games")]);
        let id = body["id"].as_i64().unwrap();
        let r = e.client.delete(format!("/api/v1/admin/uploads/{id}")).header(admin(TEST_ADMIN_SECRET)).dispatch();
        assert_eq!(r.status(), Status::NoContent);
        assert!(files_in(&e.upload_dir).is_empty());
        assert_eq!(e.client.delete(format!("/api/v1/admin/uploads/{id}")).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NotFound);
        assert_eq!(e.client.post(format!("/api/v1/admin/uploads/{id}/approve")).header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NotFound);
        let sounds: Value = e.client.get("/api/v1/sounds").dispatch().into_json().unwrap();
        assert_eq!(sounds, serde_json::json!([]));
    }

    #[test]
    fn openapi_documents_uploads_and_admin_secret() {
        let e = env();
        let doc: Value = e.client.get("/api-docs/openapi.json").dispatch().into_json().unwrap();
        for p in ["/api/v1/uploads", "/api/v1/admin/uploads", "/api/v1/admin/uploads/{id}/approve", "/api/v1/admin/uploads/{id}"] {
            assert!(doc["paths"][p].is_object(), "{p}");
        }
        assert_eq!(doc["components"]["securitySchemes"]["admin_secret"]["name"], ADMIN_HEADER);
    }
    #[test]
    fn uploads_are_limited_per_client_and_in_total() {
        let e = env_with(|c| c.limits = Some(crate::config::Limits { upload_interval_secs: 1, max_pending_uploads: 2, ..Default::default() }));
        let wav = wav_bytes(0.2);
        assert_eq!(upload(&e, &wav, &[("name", "a"), ("category", "Games")]).0, Status::Created);
        let (st, body) = upload(&e, &wav, &[("name", "b"), ("category", "Games")]);
        assert_eq!(st, Status::TooManyRequests, "second upload right away");
        assert!(body["error"].as_str().unwrap().contains("warten"), "{body}");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert_eq!(upload(&e, &wav, &[("name", "b"), ("category", "Games")]).0, Status::Created);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        // two are waiting: full until an admin decides
        let (st, body) = upload(&e, &wav, &[("name", "c"), ("category", "Games")]);
        assert_eq!(st, Status::TooManyRequests);
        assert!(body["error"].as_str().unwrap().contains("Freigabe"), "{body}");
        assert_eq!(files_in(&e.upload_dir).len(), 2, "nothing stored for refused uploads");
        assert_eq!(e.client.delete("/api/v1/admin/uploads/1").header(admin(TEST_ADMIN_SECRET)).dispatch().status(), Status::NoContent);
        std::thread::sleep(std::time::Duration::from_millis(1100));
        assert_eq!(upload(&e, &wav, &[("name", "c"), ("category", "Games")]).0, Status::Created);
    }
}
