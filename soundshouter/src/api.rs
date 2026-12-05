use std::path::PathBuf;
use crate::db::models::{Category, Sound, SubCategory};
use crate::error::AppError;
use rust_embed::{RustEmbed};

#[derive(RustEmbed)]
#[folder = "../soundshouter-vite-webapp/dist"]
struct Asset;


use rocket;
use rocket::{get, post, routes};
use rocket::serde::json::Json;
use crate::queue::{self, QueuePublisher};

use utoipa::{OpenApi};
use utoipa_swagger_ui::SwaggerUi;

use crate::db::{Db, load_sounds, load_categories, load_subcategories};


/// ensures a valid limit
/// returns min if the value is smaller than min
/// returns max if the value is larger than max
/// Values below zero will be passed as None by rocket, since it is not a valid unsigned integer.
/// The default value is the used, as if no value was passed.
fn get_limit(value: Option<u32>, default: u32, min: u32, max: u32) -> i64 {
    let mut _limit: u32 = value.unwrap_or(default);
    match _limit {
        n if n < min => min.into(),
        v if v >= min && v <= max => v.into(),
        m if m > max => max.into(),
        _ => default.into()
    }
}

/// Health check: the same as `/status`.
#[get("/")]
fn index(control: &rocket::State<Arc<Control>>, queue: &rocket::State<QueuePublisher>) -> Json<crate::control::ServerStatus> {
    Json(crate::control::server_status(control, Some(queue)))
}

#[utoipa::path(
    get,
    path="/api/v1/sounds",
    params(
        ("limit" = Option<u32>, Query, minimum = 1, maximum = 1000,
        description = "limit list length (default 10 if not set)"),
        ("skip" = Option<u32>, Query, minimum = 0, description = "offset list start")
    ),
    responses(
        (status = OK, description = "List of sounds", body = [Sound])
    )
)]
#[get("/sounds?<limit>&<skip>")]
async fn sounds(db: Db, limit: Option<u32>, skip: Option<u32>) -> Result<Json<Vec<Sound>>, AppError> {
    let _limit = get_limit(limit, 10, 1, 1000);
    let sound_list = load_sounds(
        db, _limit, skip.unwrap_or(0).into()).await;

    match sound_list {
        Ok(sounds) => Ok(Json(sounds)),
        Err(_err) => Err(AppError::DBError("could not load sounds".to_string()))
    }
}

#[utoipa::path(
    get,
    path="/api/v1/categories",
    params(
        ("limit" = Option<u32>, Query, minimum = 1, maximum = 1000,
        description = "limit list length (default 10 if not set)"),
        ("skip" = Option<u32>, Query, minimum = 0, description = "offset list start")
    ),
    responses(
        (status = OK, description = "List categories", body = [Category])
    )
)]
#[get("/categories?<limit>&<skip>")]
async fn categories(db: Db, limit: Option<u32>, skip: Option<u32>) -> Result<Json<Vec<Category>>, AppError> {
    let _limit = get_limit(limit, 10, 1, 1000);
    let category_list = load_categories(
        db, _limit, skip.unwrap_or(0).into()).await;

    match category_list {
        Ok(categories) => Ok(Json(categories)),
        Err(_err) => Err(AppError::DBError("could not load categories".to_string()))
    }
}

#[utoipa::path(
    get,
    path="/api/v1/subcategories",
    params(
        ("limit" = Option<u32>, Query, minimum = 1, maximum = 1000,
        description = "limit list length (default 10 if not set)"),
        ("skip" = Option<u32>, Query, minimum = 0, description = "offset list start")
    ),
    responses(
        (status = OK, description = "List subcategories", body = [SubCategory])
    )
)]
#[get("/subcategories?<limit>&<skip>")]
async fn subcategories(db: Db, limit: Option<u32>, skip: Option<u32>) -> Result<Json<Vec<SubCategory>>, AppError> {
    let _limit = get_limit(limit, 10, 1, 1000);
    let subcategory_list = load_subcategories(
        db, _limit, skip.unwrap_or(0).into()).await;

    match subcategory_list {
        Ok(subcategories) => Ok(Json(subcategories)),
        Err(_err) => Err(AppError::DBError("could not load categories".to_string()))
    }
}

#[utoipa::path(
    post,
    path="/api/v1/play/{id}",
    params(
        ("id" = u32, description="sound id", minimum = 1, example = json!(1)),
        ("X-Nick" = Option<String>, Header, description = "percent-encoded nickname: counts a shout for the leaderboard")
    ),
    responses(
        (status = OK, description = "Put a sound into the play queue"),
        (status = 404, description = "Sound was withdrawn by an admin"),
        (status = 429, description = "Too many plays from this client ([limits] play_interval_ms)"),
        (status = 503, description = "Couldn't put the sound in queue, or playback is paused (`error: paused`)")
    )
)]
#[post("/play/<id>")]
async fn play(id: u32, queue: &rocket::State<QueuePublisher>, db: Db, nick: crate::leaderboard::Nick,
              ip: Option<std::net::IpAddr>, limiter: &rocket::State<crate::leaderboard::Limiter>,
              events: &rocket::State<crate::events::Events>, control: &rocket::State<Arc<Control>>,
              config: &rocket::State<Config>) -> Result<Json<u32>, AppError> {
    if control.is_paused() {
        return Err(AppError::Paused);
    }
    let interval = std::time::Duration::from_millis(config.limits().play_interval_ms);
    if !limiter.allow(ip, "play", interval, std::time::Instant::now()) {
        return Err(AppError::TooMany);
    }
    if crate::sounds_admin::is_hidden(&db, id).await {
        return Err(AppError::NotFound(format!("sound {} was withdrawn", id)));
    }
    queue.publish(id).await
        .map_err(|e| AppError::QueueError(format!("could not queue sound {}: {}", id, e)))?;
    // count first: browsers reload the leaderboard when the event arrives
    crate::leaderboard::count_shout(&db, limiter, ip, nick.clone()).await;
    crate::events::announce(&db, events, limiter, ip, id, &nick, "shout").await;
    Ok(id.into())
}

use std::sync::Arc;
use crate::config::Config;
use crate::control::{AdminThrottle, Control};

use rocket::http::{ContentType, Header, Status};
use rocket::request::{FromRequest, Outcome};
use rocket::response::{self, Responder, Response};
use rocket::Request;
use std::borrow::Cow;
use std::ffi::OsStr;
use std::io::Cursor;

/// Vite puts content-hashed file names under `assets/`, so these never change and
/// may be cached forever. Everything else (index.html, ...) is revalidated via ETag.
const CACHE_IMMUTABLE: &str = "public, max-age=31536000, immutable";
const CACHE_REVALIDATE: &str = "no-cache";

/// Value of the `If-None-Match` request header, if any.
struct IfNoneMatch(Option<String>);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for IfNoneMatch {
    type Error = std::convert::Infallible;

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        Outcome::Success(IfNoneMatch(req.headers().get_one("If-None-Match").map(str::to_string)))
    }
}

impl IfNoneMatch {
    fn matches(&self, etag: &str) -> bool {
        self.0.as_deref().is_some_and(|v| {
            v.split(',').map(str::trim).any(|t| t == "*" || t.trim_start_matches("W/") == etag)
        })
    }
}

/// An embedded web app file with `Cache-Control` and `ETag` headers, or an empty
/// `304 Not Modified` if the browser already has this version.
struct WebAsset {
    content_type: ContentType,
    data: Cow<'static, [u8]>,
    etag: String,
    cache_control: &'static str,
    not_modified: bool,
}

impl<'r> Responder<'r, 'static> for WebAsset {
    fn respond_to(self, _req: &'r Request<'_>) -> response::Result<'static> {
        let mut res = Response::build();
        res.header(Header::new("Cache-Control", self.cache_control))
            .header(Header::new("ETag", self.etag));
        if self.not_modified {
            res.status(Status::NotModified);
        } else {
            res.header(self.content_type)
                .sized_body(self.data.len(), Cursor::new(self.data));
        }
        res.ok()
    }
}

#[get("/<file..>")]
fn web_app(file: PathBuf, if_none_match: IfNoneMatch) -> Option<WebAsset> {
    let _file = if file.display().to_string() == "" {
        PathBuf::from("index.html".to_string())
    }
    else { file };
    let filename = _file.display().to_string();

    let asset = Asset::get(&filename)?;
    let content_type = _file
        .extension()
        .and_then(OsStr::to_str)
        .and_then(|ext| match ext {
            "webmanifest" => Some(ContentType::new("application", "manifest+json")),
            _ => ContentType::from_extension(ext),
        })
        .unwrap_or(ContentType::Bytes);
    let etag = format!("\"{}\"", asset.metadata.sha256_hash().iter()
        .take(16).map(|b| format!("{:02x}", b)).collect::<String>());
    let cache_control = if filename.starts_with("assets/") { CACHE_IMMUTABLE } else { CACHE_REVALIDATE };

    Some(WebAsset {
        content_type,
        not_modified: if_none_match.matches(&etag),
        data: asset.data,
        etag,
        cache_control,
    })
}

#[derive(OpenApi)]
#[openapi(
    info(description = "sounds"),
    paths(sounds, categories, subcategories, play,
          crate::uploads::create_upload, crate::uploads::admin_check, crate::uploads::list_uploads,
          crate::uploads::upload_audio, crate::uploads::approve_upload, crate::uploads::reject_upload,
          crate::uploads::upload_status,
          crate::sounds_admin::list_sounds, crate::sounds_admin::sound_audio, crate::sounds_admin::hide_sound,
          crate::sounds_admin::show_sound, crate::sounds_admin::delete_sound, crate::sounds_admin::change_sound,
          crate::sounds_admin::trim_sound, crate::sounds_admin::restore_original,
          crate::categories_admin::list_categories, crate::categories_admin::rename_category,
          crate::categories_admin::delete_category, crate::categories_admin::merge_category,
          crate::categories_admin::change_subcategory, crate::categories_admin::delete_subcategory,
          crate::treff::treff_play, crate::leaderboard::leaderboard, crate::leaderboard::post_game,
          crate::leaderboard::delete_entry, crate::leaderboard::reset, crate::events::events,
          crate::control::status, crate::control::pause, crate::control::resume, crate::control::shutdown,
          crate::control::get_mixer, crate::control::put_mixer, crate::ticker::ticker, crate::ticker::set_ticker,
          crate::party::api::party_state, crate::party::api::search, crate::party::api::album, crate::party::api::artist, crate::party::api::request, crate::party::api::vote, crate::party::api::downvote,
          crate::party::api::unvote, crate::party::api::history, crate::party::api::spotify_callback,
          crate::party::api::admin_state, crate::party::api::set_credentials, crate::party::api::skip,
            crate::party::api::stop, crate::party::api::play, crate::party::api::restart_player,
            crate::party::api::playlists, crate::party::api::set_fallback, crate::party::api::settings,
            crate::party::api::remove_saved_playlist,
          crate::party::api::remove_request, crate::party::api::clear_requests, crate::party::api::spotify_login,
          crate::party::api::spotify_callback_pasted, crate::party::api::spotify_logout, crate::party::api::export),
    components(schemas(Category, SubCategory, Sound, crate::db::models::Upload,
                       crate::uploads::UploadFormDoc, crate::uploads::ApproveRequest,
                       crate::uploads::UploadCreated, crate::uploads::StatusRequest, crate::uploads::UploadStatus,
                       crate::sounds_admin::AdminSound, crate::sounds_admin::AdminSoundRow, crate::sounds_admin::SoundPage,
                       crate::sounds_admin::SoundChanges, crate::sounds_admin::AudioFormDoc, crate::events::SoundChange,
                       crate::categories_admin::CategoryOverview, crate::categories_admin::SubOverview,
                       crate::categories_admin::Rename, crate::categories_admin::SubChange, crate::categories_admin::Merge,
                       crate::leaderboard::Entry, crate::leaderboard::Board, crate::leaderboard::GameResult,
                       crate::events::PlayEvent, crate::control::ServerStatus, crate::control::ControlEvent, crate::control::Mixer, crate::ticker::TickerLines,
                       crate::events::PartyEvent, crate::events::UploadsEvent, crate::party::Track, crate::party::SearchPage, crate::party::ProviderStatus,
                       crate::party::engine::NowState, crate::party::store::Entry, crate::party::store::Requested,
                       crate::party::api::PartyState, crate::party::api::RequestBody, crate::party::api::AdminPartyState,
                       crate::party::api::LoginStart, crate::party::api::CallbackBody, crate::party::api::ExportBody,
                       crate::party::api::Exported, crate::party::soloist_proc::PlayerProcess,
                       crate::party::Playlist, crate::party::api::FallbackBody,
                       crate::party::Artist, crate::party::Album, crate::party::AlbumPage, crate::party::ArtistPage,
                       crate::party::store::Downvoted, crate::party::api::PartySettings)),
    modifiers(&AdminSecurity)
)]
struct ApiDoc;

/// Documents the admin secret header as an API key.
struct AdminSecurity;

impl utoipa::Modify for AdminSecurity {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme("admin_secret",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::new(crate::uploads::ADMIN_HEADER))));
    }
}

/// Assembles the API, web app and Swagger UI with its own [`Control`] (tests).
#[cfg(test)]
pub fn build_rocket(figment: rocket::figment::Figment, conf: Config) -> rocket::Rocket<rocket::Build> {
    build_rocket_with(figment, conf, Arc::new(Control::default()))
}

/// Assembles the API, web app and Swagger UI. `control` is shared with the audio player.
pub fn build_rocket_with(figment: rocket::figment::Figment, conf: Config, control: Arc<Control>) -> rocket::Rocket<rocket::Build> {
    let party = crate::party::Party::from_config(&conf);
    build_rocket_party(figment, conf, control, party)
}

/// Like [`build_rocket_with`], with a given party state (tests use mocked providers).
pub fn build_rocket_party(figment: rocket::figment::Figment, conf: Config, control: Arc<Control>,
                          party: Option<Arc<crate::party::Party>>) -> rocket::Rocket<rocket::Build> {
    use rocket::data::{Limits, ToByteUnit};
    // The client address is used for the rate limits. Rocket would take it from the
    // X-Real-IP header, which any client can set; only trust a header that the
    // operator names (behind a reverse proxy).
    let api = conf.api.clone().unwrap_or_default();
    let mut figment = match &api.ip_header {
        Some(h) if !h.trim().is_empty() => figment.merge(("ip_header", h.trim().to_string())),
        _ => figment.merge(("ip_header", false)),
    };
    if let Some(address) = api.address {
        figment = figment.merge(("address", address));
    }
    if let Some(port) = api.port {
        figment = figment.merge(("port", port));
    }
    let limits_conf = conf.limits();
    let throttle = AdminThrottle::new(limits_conf.admin_max_failures,
                                      std::time::Duration::from_secs(limits_conf.admin_lock_secs));
    // uploads: the file limit is checked again in the handler with a proper message
    let max = conf.upload_limits().max_bytes;
    let limits = Limits::default()
        .limit("file", (max + 1).bytes())
        .limit("data-form", (max + 64 * 1024).bytes());

    let db_uri = conf.general.db_uri.clone();
    crate::control::load_mixer(&crate::control::mixer_path(&conf), &control, party.as_deref());
    if let Some(p) = &party {
        let path = std::path::Path::new(&conf.general.db_uri).parent().map(|d| d.join("party.json"))
            .unwrap_or_else(|| std::path::PathBuf::from("party.json"));
        p.use_settings(path);
    }
    let events = crate::events::Events::default();
    let ticker = crate::ticker::Ticker::for_config(&conf);
    let engine_party = party.clone();
    let engine_control = control.clone();
    let engine_events = events.clone();
    rocket::custom(figment.merge(("limits", limits)))
        .attach(Db::fairing())
        .attach(rocket::fairing::AdHoc::on_liftoff("party engine", move |_| Box::pin(async move {
            if let Some(party) = engine_party.filter(|p| p.run_engine) {
                party.provider.start();
                let engine = crate::party::engine::Engine::new(party, engine_control, engine_events, &db_uri);
                rocket::tokio::spawn(engine.run());
            }
        })))
        .manage(crate::party::api::PartyHandle(party))
        .manage(conf)
        .manage(control)
        .manage(throttle)
        .manage(crate::treff::Relay::default())
        .manage(crate::leaderboard::Limiter::default())
        .manage(ticker)
        .manage(events)
        .attach(queue::fairing())
        .mount("/api/v1", routes![
            index, sounds, categories, subcategories, play,
            crate::control::status, crate::control::pause, crate::control::resume, crate::control::shutdown,
            crate::control::get_mixer, crate::control::put_mixer, crate::ticker::ticker, crate::ticker::set_ticker,
            crate::uploads::create_upload, crate::uploads::admin_check, crate::uploads::list_uploads,
            crate::uploads::upload_audio, crate::uploads::approve_upload, crate::uploads::reject_upload,
            crate::uploads::upload_status,
            crate::sounds_admin::list_sounds, crate::sounds_admin::sound_audio, crate::sounds_admin::hide_sound,
            crate::sounds_admin::show_sound, crate::sounds_admin::delete_sound, crate::sounds_admin::change_sound,
            crate::sounds_admin::trim_sound, crate::sounds_admin::restore_original,
            crate::categories_admin::list_categories, crate::categories_admin::rename_category,
            crate::categories_admin::delete_category, crate::categories_admin::merge_category,
            crate::categories_admin::change_subcategory, crate::categories_admin::delete_subcategory,
            crate::treff::treff_ws, crate::treff::treff_play,
            crate::leaderboard::leaderboard, crate::leaderboard::post_game,
            crate::leaderboard::delete_entry, crate::leaderboard::reset, crate::events::events,
            crate::party::api::party_state, crate::party::api::search, crate::party::api::album, crate::party::api::artist, crate::party::api::request, crate::party::api::vote, crate::party::api::downvote,
            crate::party::api::unvote, crate::party::api::history, crate::party::api::spotify_callback,
            crate::party::api::admin_state, crate::party::api::set_credentials, crate::party::api::skip,
            crate::party::api::stop, crate::party::api::play, crate::party::api::restart_player,
            crate::party::api::playlists, crate::party::api::set_fallback, crate::party::api::settings,
            crate::party::api::remove_saved_playlist,
            crate::party::api::remove_request, crate::party::api::clear_requests, crate::party::api::spotify_login,
            crate::party::api::spotify_callback_pasted, crate::party::api::spotify_logout, crate::party::api::export])
        .mount("/", routes![web_app])
        .mount(
            "/",
            SwaggerUi::new("/swagger-ui/<_..>")
                .url("/api-docs/openapi.json", ApiDoc::openapi()),
        )
}

/// Shortest admin secret that is not warned about.
const MIN_SECRET_LEN: usize = 12;

/// Runs the API until it is shut down. Blocks; starts its own async runtime.
pub fn run_api(conf: Config, control: Arc<Control>) -> Result<(), rocket::Error> {
    match conf.admin_secret() {
        None => log::warn!("admin functions disabled: set [admin] secret in config.toml to approve uploads"),
        Some(s) if s.chars().count() < MIN_SECRET_LEN =>
            log::warn!("the admin secret is shorter than {} characters and easy to guess: use e.g. `openssl rand -hex 24`", MIN_SECRET_LEN),
        Some(_) => {}
    }

    rocket::execute(async move {
        build_rocket_with(rocket::Config::figment(), conf, control)
            .launch()
            .await
            .map(|_| ())
    })
}

#[cfg(test)]
mod tests {
    //! Integration tests for the HTTP API. The Rocket instance is assembled like in
    //! `run_api`, but with a temporary database and without reading the user config.
    use super::*;
    use crate::config::Config;
    use crate::test_util::{start_broker, test_config, TestDb};
    use rocket::http::Status;
    use rocket::local::blocking::Client;
    use rocket::{Build, Rocket};
    use serde_json::Value;
    use std::time::Duration;

    fn rocket_for(db_uri: &str, conf: Config) -> Rocket<Build> {
        let figment = rocket::Config::figment()
            .merge(("databases.soundshouter.url", db_uri))
            .merge(("databases.soundshouter.timeout", 5))
            .merge(("log_level", "off"));
        build_rocket(figment, conf)
    }

    fn client(db: &TestDb) -> Client {
        let conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "test/queue");
        Client::tracked(rocket_for(&db.uri, conf)).expect("valid rocket")
    }

    fn get_json(c: &Client, uri: &str) -> Value {
        let r = c.get(uri.to_string()).dispatch();
        assert_eq!(r.status(), Status::Ok, "GET {}", uri);
        r.into_json().unwrap()
    }

    fn ids(v: &Value) -> Vec<i64> {
        v.as_array().unwrap().iter().map(|s| s["id"].as_i64().unwrap()).collect()
    }

    #[test]
    fn get_limit_clamps_and_defaults() {
        assert_eq!(get_limit(None, 10, 1, 1000), 10);
        assert_eq!(get_limit(Some(0), 10, 1, 1000), 1);
        assert_eq!(get_limit(Some(1), 10, 1, 1000), 1);
        assert_eq!(get_limit(Some(55), 10, 1, 1000), 55);
        assert_eq!(get_limit(Some(1000), 10, 1, 1000), 1000);
        assert_eq!(get_limit(Some(1001), 10, 1, 1000), 1000);
        assert_eq!(get_limit(Some(u32::MAX), 10, 1, 1000), 1000);
    }

    #[test]
    fn health_endpoint() {
        let db = TestDb::new();
        let c = client(&db);
        let health = get_json(&c, "/api/v1/");
        assert_eq!(health["status"], "ok");
        assert_eq!(health["paused"], false);
        assert_eq!(health["queue_connected"], false, "no broker in this test");
        assert_eq!(health["player"], "starting", "no audio player in this test");
        assert_eq!(get_json(&c, "/api/v1/status"), health);
    }

    #[test]
    fn empty_database_returns_empty_lists() {
        let db = TestDb::new();
        let c = client(&db);
        for uri in ["/api/v1/sounds", "/api/v1/categories", "/api/v1/subcategories"] {
            assert_eq!(get_json(&c, uri), serde_json::json!([]), "{}", uri);
        }
    }

    #[test]
    fn sounds_default_limit_is_10() {
        let db = TestDb::new();
        db.seed(15);
        assert_eq!(ids(&get_json(&client(&db), "/api/v1/sounds")), (1..=10).collect::<Vec<_>>());
    }

    #[test]
    fn sounds_limit_and_skip() {
        let db = TestDb::new();
        db.seed(15);
        let c = client(&db);
        assert_eq!(ids(&get_json(&c, "/api/v1/sounds?limit=3&skip=2")), vec![3, 4, 5]);
        assert_eq!(ids(&get_json(&c, "/api/v1/sounds?skip=14")), vec![15]);
        assert_eq!(ids(&get_json(&c, "/api/v1/sounds?skip=100")), Vec::<i64>::new());
        assert_eq!(get_json(&c, "/api/v1/sounds?limit=1000").as_array().unwrap().len(), 15);
    }

    /// The web app pages with limit=1000 and skip, so more than 1000 sounds must come
    /// back complete and in a stable (id) order.
    #[test]
    fn sounds_can_be_paged_beyond_1000() {
        let db = TestDb::new();
        db.seed(1005);
        let c = client(&db);
        let mut all = ids(&get_json(&c, "/api/v1/sounds?limit=1000"));
        assert_eq!(all.len(), 1000);
        all.extend(ids(&get_json(&c, "/api/v1/sounds?limit=1000&skip=1000")));
        assert_eq!(all, (1..=1005).collect::<Vec<_>>());
    }

    #[test]
    fn sounds_limit_out_of_range_is_clamped() {
        let db = TestDb::new();
        db.seed(15);
        let c = client(&db);
        assert_eq!(ids(&get_json(&c, "/api/v1/sounds?limit=0")), vec![1]);
        assert_eq!(get_json(&c, "/api/v1/sounds?limit=5000").as_array().unwrap().len(), 15);
        // negative / non-numeric values fall back to the default (documented in get_limit)
        assert_eq!(get_json(&c, "/api/v1/sounds?limit=-1").as_array().unwrap().len(), 10);
        assert_eq!(get_json(&c, "/api/v1/sounds?limit=abc").as_array().unwrap().len(), 10);
    }

    #[test]
    fn sound_json_shape_hides_file_path() {
        let db = TestDb::new();
        let s = db.seed(3);
        let v = get_json(&client(&db), "/api/v1/sounds?limit=3");
        let third = &v[2];
        assert_eq!(third["name"], "sound_03");
        assert_eq!(third["duration"], 3.0);
        assert_eq!(third["play_count"], 0);
        assert_eq!(third["category_id"], s.movies);
        assert_eq!(third["subcategory_id"], s.starwars);
        assert!(v[0]["subcategory_id"].is_null());
        assert!(third.get("path").is_none(), "file system path must not be exposed");
    }

    #[test]
    fn categories_and_subcategories() {
        let db = TestDb::new();
        let s = db.seed(0);
        let c = client(&db);
        assert_eq!(get_json(&c, "/api/v1/categories"), serde_json::json!([
            {"id": s.movies, "name": "Movies"}, {"id": s.games, "name": "Games"}]));
        assert_eq!(get_json(&c, "/api/v1/subcategories"), serde_json::json!([
            {"id": s.starwars, "name": "StarWars", "category_id": s.movies},
            {"id": s.doom, "name": "Doom", "category_id": s.games}]));
        assert_eq!(get_json(&c, "/api/v1/categories?skip=1&limit=1").as_array().unwrap().len(), 1);
    }

    /// The web app calls `/api/v1/categories` and `/api/v1/subcategories` without
    /// `limit`, so only the first 10 entries ever reach the UI.
    #[test]
    fn categories_default_limit_is_10() {
        let db = TestDb::new();
        let conn = &mut db.conn();
        for i in 0..12 {
            crate::db::get_or_create_category(conn, &format!("cat{}", i)).unwrap();
        }
        let c = client(&db);
        assert_eq!(get_json(&c, "/api/v1/categories").as_array().unwrap().len(), 10);
        assert_eq!(get_json(&c, "/api/v1/categories?limit=1000").as_array().unwrap().len(), 12);
    }

    #[test]
    fn database_error_returns_500() {
        let db = TestDb::unmigrated(); // no tables
        let c = client(&db);
        for uri in ["/api/v1/sounds", "/api/v1/categories", "/api/v1/subcategories"] {
            assert_eq!(c.get(uri).dispatch().status(), Status::InternalServerError, "{}", uri);
        }
    }

    #[test]
    fn web_app_serves_embedded_index() {
        // needs a built web app in ../soundshouter-vite-webapp/dist (npm run build)
        let db = TestDb::new();
        let c = client(&db);
        let r = c.get("/").dispatch();
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.content_type(), Some(ContentType::HTML));
        assert!(r.into_string().unwrap().contains("id=\"app\""));

        let r = c.get("/index.html").dispatch();
        assert_eq!(r.status(), Status::Ok);
        let r = c.get("/manifest.webmanifest").dispatch();
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.content_type().map(|c| c.to_string()), Some("application/manifest+json".to_string()));
        assert_eq!(c.get("/favicon.svg").dispatch().content_type(), Some(ContentType::SVG));
        assert_eq!(c.get("/does-not-exist.js").dispatch().status(), Status::NotFound);
        assert_eq!(c.get("/api/v1/unknown").dispatch().status(), Status::NotFound);
    }

    #[test]
    fn web_app_cache_headers_and_etag() {
        // needs a built web app in ../soundshouter-vite-webapp/dist (npm run build)
        let db = TestDb::new();
        let c = client(&db);

        // index.html: always revalidated, answered with 304 if unchanged
        let r = c.get("/").dispatch();
        assert_eq!(r.headers().get_one("Cache-Control"), Some(CACHE_REVALIDATE));
        let etag = r.headers().get_one("ETag").expect("etag").to_string();
        assert!(etag.starts_with('"') && etag.ends_with('"'), "{}", etag);
        let html = r.into_string().unwrap();

        let r = c.get("/").header(Header::new("If-None-Match", etag.clone())).dispatch();
        assert_eq!(r.status(), Status::NotModified);
        assert_eq!(r.headers().get_one("ETag"), Some(etag.as_str()));
        assert!(r.into_bytes().unwrap_or_default().is_empty());
        let r = c.get("/").header(Header::new("If-None-Match", format!("\"other\", W/{}", etag))).dispatch();
        assert_eq!(r.status(), Status::NotModified, "weak and listed etags match too");
        let r = c.get("/").header(Header::new("If-None-Match", "\"stale\"")).dispatch();
        assert_eq!(r.status(), Status::Ok);

        // hashed assets: cached forever
        let js = html.split('"').find(|p| p.starts_with("/assets/") && p.ends_with(".js")).expect("script tag");
        let r = c.get(js.to_string()).dispatch();
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.content_type(), Some(ContentType::JavaScript));
        assert_eq!(r.headers().get_one("Cache-Control"), Some(CACHE_IMMUTABLE));

        // API responses are not affected
        assert!(c.get("/api/v1/sounds").dispatch().headers().get_one("Cache-Control").is_none());
    }

    #[test]
    fn play_without_reachable_queue_returns_503() {
        let db = TestDb::new();
        let c = client(&db); // MQTT port 1: nothing listens there
        let started = std::time::Instant::now();
        assert_eq!(c.post("/api/v1/play/1").dispatch().status(), Status::ServiceUnavailable);
        assert!(started.elapsed() < Duration::from_secs(5), "request must not hang");
    }

    #[test]
    fn openapi_document_lists_all_endpoints() {
        let db = TestDb::new();
        let c = client(&db);
        let doc = get_json(&c, "/api-docs/openapi.json");
        let mut paths: Vec<&str> = doc["paths"].as_object().unwrap().keys().map(|k| k.as_str()).collect();
        paths.sort();
        assert_eq!(paths, ["/api/v1/admin/categories", "/api/v1/admin/categories/{id}", "/api/v1/admin/categories/{id}/merge",
                           "/api/v1/admin/check", "/api/v1/admin/leaderboard", "/api/v1/admin/leaderboard/{nick}",
                           "/api/v1/admin/mixer",
                           "/api/v1/admin/party", "/api/v1/admin/party/credentials", "/api/v1/admin/party/export", "/api/v1/admin/party/fallback",
                           "/api/v1/admin/party/play", "/api/v1/admin/party/player/restart", "/api/v1/admin/party/playlists", "/api/v1/admin/party/playlists/saved",
                           "/api/v1/admin/party/requests", "/api/v1/admin/party/requests/{id}", "/api/v1/admin/party/settings", "/api/v1/admin/party/skip",
                           "/api/v1/admin/party/spotify/account", "/api/v1/admin/party/spotify/callback", "/api/v1/admin/party/spotify/login",
                           "/api/v1/admin/party/stop",
                           "/api/v1/admin/pause", "/api/v1/admin/resume", "/api/v1/admin/shutdown",
                           "/api/v1/admin/sounds", "/api/v1/admin/sounds/{id}", "/api/v1/admin/sounds/{id}/audio",
                           "/api/v1/admin/sounds/{id}/hide", "/api/v1/admin/sounds/{id}/restore", "/api/v1/admin/sounds/{id}/show",
                           "/api/v1/admin/subcategories/{id}", "/api/v1/admin/ticker",
                           "/api/v1/admin/uploads", "/api/v1/admin/uploads/{id}",
                           "/api/v1/admin/uploads/{id}/approve", "/api/v1/admin/uploads/{id}/audio",
                           "/api/v1/categories", "/api/v1/events", "/api/v1/leaderboard", "/api/v1/leaderboard/{game}",
                           "/api/v1/party", "/api/v1/party/album", "/api/v1/party/artist", "/api/v1/party/history", "/api/v1/party/requests", "/api/v1/party/requests/{id}/downvote", "/api/v1/party/requests/{id}/vote",
                           "/api/v1/party/search", "/api/v1/party/spotify/callback",
                           "/api/v1/play/{id}", "/api/v1/sounds", "/api/v1/status", "/api/v1/subcategories", "/api/v1/ticker",
                           "/api/v1/treff/play/{id}", "/api/v1/uploads", "/api/v1/uploads/status"]);
        for schema in ["Sound", "Category", "SubCategory"] {
            assert!(doc["components"]["schemas"][schema].is_object(), "{}", schema);
        }
        assert_eq!(c.get("/swagger-ui/").dispatch().status(), Status::Ok);
    }

    /// POST /api/v1/play/{id} publishes the id on the configured MQTT topic. Uses the
    /// embedded rumqttd broker on a free port and a subscriber that plays the role
    /// of the audio player.
    #[test]
    fn play_publishes_sound_id_via_mqtt() {
        use rumqttc::{Client as MqttClient, Event, Incoming, MqttOptions, QoS};
        use std::sync::mpsc;

        let db = TestDb::new();
        let port = start_broker(db.dir.path());
        let topic = "test/queue";

        let mut opts = MqttOptions::new("test-player", "127.0.0.1", port);
        opts.set_keep_alive(Duration::from_secs(5));
        let (sub, mut conn) = MqttClient::new(opts, 10);
        sub.subscribe(topic, QoS::AtMostOnce).unwrap();

        let (subscribed_tx, subscribed_rx) = mpsc::channel();
        let (msg_tx, msg_rx) = mpsc::channel();
        std::thread::spawn(move || {
            for ev in conn.iter() {
                match ev {
                    Ok(Event::Incoming(Incoming::SubAck(_))) => { let _ = subscribed_tx.send(()); }
                    Ok(Event::Incoming(Incoming::Publish(p))) => {
                        let _ = msg_tx.send((p.topic.clone(), String::from_utf8(p.payload.to_vec()).unwrap()));
                    }
                    Err(_) => break,
                    _ => {}
                }
            }
        });
        subscribed_rx.recv_timeout(Duration::from_secs(5)).expect("subscribed");

        let conf = test_config(&db.uri, db.dir.path().join("sounds"), port, topic);
        let c = Client::tracked(rocket_for(&db.uri, conf)).unwrap();
        let r = c.post("/api/v1/play/42").dispatch();
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.into_json::<u32>(), Some(42));

        let (t, payload) = msg_rx.recv_timeout(Duration::from_secs(5)).expect("message on queue");
        assert_eq!(t, topic);
        assert_eq!(payload, "42");

        // further plays reuse the persistent connection and all arrive in order
        for id in 1..=20u32 {
            assert_eq!(c.post(format!("/api/v1/play/{}", id)).dispatch().status(), Status::Ok);
        }
        for id in 1..=20u32 {
            let (_, payload) = msg_rx.recv_timeout(Duration::from_secs(5)).expect("message on queue");
            assert_eq!(payload, id.to_string());
        }
    }

    /// The game's sound endpoint: one sound per room within the cooldown, normal plays unaffected.
    #[test]
    fn treff_play_has_a_cooldown_per_room() {
        let db = TestDb::new();
        let port = start_broker(db.dir.path());
        let conf = test_config(&db.uri, db.dir.path().join("sounds"), port, "test/queue");
        let c = Client::tracked(rocket_for(&db.uri, conf)).unwrap();
        let mut ok = false;
        for _ in 0..50 { // the publisher connects in the background
            if c.post("/api/v1/treff/play/1?room=lan").dispatch().status() == Status::Ok { ok = true; break; }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(ok, "first game sound is played");
        let r = c.post("/api/v1/treff/play/2?room=lan").dispatch();
        assert_eq!(r.status(), Status::TooManyRequests);
        let left: u64 = r.headers().get_one("Retry-After").unwrap().parse().unwrap();
        assert!((1..=10).contains(&left), "{}", left);
        assert_eq!(r.into_json::<Value>().unwrap()["retry_after"], left);
        assert_eq!(c.post("/api/v1/treff/play/2?room=anderer").dispatch().status(), Status::Ok);
        assert_eq!(c.post("/api/v1/treff/play/2").dispatch().status(), Status::Ok, "default room");
        assert_eq!(c.post("/api/v1/play/2").dispatch().status(), Status::Ok, "SHOUT buttons have no cooldown");
        assert_eq!(c.post("/api/v1/play/3").dispatch().status(), Status::Ok);
    }

    #[test]
    fn treff_play_can_be_disabled_and_failed_plays_do_not_start_the_cooldown() {
        let db = TestDb::new();
        let mut conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "test/queue");
        conf.treff = Some(crate::config::Treff { sounds: false, sound_cooldown_secs: 10 });
        let c = Client::tracked(rocket_for(&db.uri, conf)).unwrap();
        assert_eq!(c.post("/api/v1/treff/play/1").dispatch().status(), Status::Forbidden);

        let c = client(&db); // MQTT port 1: nothing listens there
        assert_eq!(c.post("/api/v1/treff/play/1").dispatch().status(), Status::ServiceUnavailable);
        assert_eq!(c.post("/api/v1/treff/play/1").dispatch().status(), Status::ServiceUnavailable,
                   "not 429: the failed play gave the slot back");
    }

    fn nick(n: &str) -> rocket::http::Header<'static> {
        rocket::http::Header::new("X-Nick", n.to_string())
    }

    /// client with a running broker, so /play succeeds
    fn playing_client(db: &TestDb) -> Client {
        let port = start_broker(db.dir.path());
        let conf = test_config(&db.uri, db.dir.path().join("sounds"), port, "test/queue");
        let c = Client::tracked(rocket_for(&db.uri, conf)).unwrap();
        for _ in 0..50 { // the publisher connects in the background
            if c.post("/api/v1/play/1").dispatch().status() == Status::Ok { return c; }
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("queue not reachable");
    }

    #[test]
    fn shouts_with_nickname_count_and_are_announced() {
        let db = TestDb::new();
        db.seed(3);
        let c = playing_client(&db);
        let mut events = c.rocket().state::<crate::events::Events>().unwrap().subscribe();
        std::thread::sleep(Duration::from_millis(1100)); // per-IP limits from the warm-up play

        assert_eq!(c.post("/api/v1/play/2").header(nick("J%C3%B6rg")).dispatch().status(), Status::Ok);
        let ev = events.try_recv().expect("event");
        assert_eq!((ev.nick.as_str(), ev.sound_id, ev.name.as_str(), ev.source), ("Jörg", 2, "sound_02", "shout"));

        // within a second from the same client: plays, but neither counted nor announced again
        assert_eq!(c.post("/api/v1/play/3").header(nick("J%C3%B6rg")).dispatch().status(), Status::Ok);
        assert!(events.try_recv().is_err());
        std::thread::sleep(Duration::from_millis(1100));
        assert_eq!(c.post("/api/v1/play/3").header(nick("j%C3%B6rg")).dispatch().status(), Status::Ok);
        assert_eq!(events.try_recv().unwrap().name, "sound_03");
        std::thread::sleep(Duration::from_millis(1100));
        // no nickname: plays as "Gast", not counted
        assert_eq!(c.post("/api/v1/play/1").dispatch().status(), Status::Ok);
        assert_eq!(events.try_recv().unwrap().nick, "Gast");
        std::thread::sleep(Duration::from_millis(400));
        // unknown sound id: queued, but nothing to announce
        assert_eq!(c.post("/api/v1/play/99").header(nick("Kim")).dispatch().status(), Status::Ok);
        assert!(events.try_recv().is_err());

        let board = get_json(&c, "/api/v1/leaderboard");
        assert_eq!(board["shout_weight"], 10);
        let rows: Vec<(String, i64)> = board["entries"].as_array().unwrap().iter()
            .map(|e| (e["nick"].as_str().unwrap().to_string(), e["shouts"].as_i64().unwrap())).collect();
        assert_eq!(rows, [("Jörg".to_string(), 2), ("Kim".to_string(), 1)]);
        assert_eq!(board["entries"][0]["score"], 20);
    }

    #[test]
    fn game_sounds_are_announced_as_game() {
        let db = TestDb::new();
        db.seed(2);
        let c = playing_client(&db);
        let mut events = c.rocket().state::<crate::events::Events>().unwrap().subscribe();
        std::thread::sleep(Duration::from_millis(400));
        assert_eq!(c.post("/api/v1/treff/play/2?room=x").header(nick("Anna")).dispatch().status(), Status::Ok);
        let ev = events.try_recv().unwrap();
        assert_eq!((ev.nick.as_str(), ev.source), ("Anna", "game"));
        let board = get_json(&c, "/api/v1/leaderboard");
        assert!(board["entries"].as_array().unwrap().is_empty(), "game sounds are no shouts");
    }

    #[test]
    fn game_results_limits_ranking_and_admin_reset() {
        let db = TestDb::new();
        let c = client(&db);
        let post = |game: &str, body: &str, n: Option<&str>| {
            let mut r = c.post(format!("/api/v1/leaderboard/{}", game)).header(ContentType::JSON).body(body.to_string());
            if let Some(n) = n { r = r.header(nick(n)); }
            let r = r.dispatch();
            (r.status(), r.into_json::<Value>().unwrap_or(Value::Null))
        };
        let (st, e) = post("jumprun", r#"{"points":300,"seconds":20}"#, Some("Anna"));
        assert_eq!(st, Status::Ok);
        assert_eq!((e["jumprun_best"].as_i64(), e["score"].as_i64(), e["rank"].as_i64()), (Some(300), Some(300), Some(1)));
        // same client again right away: rate limit
        assert_eq!(post("keller", r#"{"points":10,"seconds":20}"#, Some("Anna")).0, Status::TooManyRequests);
        std::thread::sleep(Duration::from_millis(3100));
        // checks before the rate limit
        assert_eq!(post("jumprun", r#"{"points":1101,"seconds":20}"#, Some("Anna")).0, Status::UnprocessableEntity);
        assert_eq!(post("jumprun", r#"{"points":1,"seconds":0}"#, Some("Anna")).0, Status::UnprocessableEntity);
        assert_eq!(post("jumprun", r#"{"points":1,"seconds":5}"#, None).0, Status::BadRequest);
        assert_eq!(post("jumprun", r#"{"points":1,"seconds":5,"nick":"<b>"}"#, None).0, Status::BadRequest);
        assert_eq!(post("pong", r#"{"points":1,"seconds":5}"#, Some("Anna")).0, Status::NotFound);
        let (st, e) = post("keller", r#"{"points":500,"seconds":60,"nick":"Ben"}"#, None);
        assert_eq!(st, Status::Ok);
        assert_eq!(e["keller_best"], 500);

        let board = get_json(&c, "/api/v1/leaderboard?limit=1&me=anna");
        assert_eq!(board["entries"].as_array().unwrap().len(), 1);
        assert_eq!(board["entries"][0]["nick"], "Ben");
        assert_eq!(board["me"]["nick"], "Anna");
        assert_eq!(board["me"]["rank"], 2);

        // admin: delete one, then reset
        let secret = rocket::http::Header::new(crate::uploads::ADMIN_HEADER, crate::test_util::TEST_ADMIN_SECRET);
        assert_eq!(c.delete("/api/v1/admin/leaderboard/Ben").dispatch().status(), Status::Unauthorized);
        assert_eq!(c.delete("/api/v1/admin/leaderboard/Ben").header(secret.clone()).dispatch().status(), Status::NoContent);
        assert_eq!(c.delete("/api/v1/admin/leaderboard/Ben").header(secret.clone()).dispatch().status(), Status::NotFound);
        assert_eq!(get_json(&c, "/api/v1/leaderboard")["entries"].as_array().unwrap().len(), 1);
        assert_eq!(c.delete("/api/v1/admin/leaderboard").header(secret).dispatch().status(), Status::NoContent);
        assert!(get_json(&c, "/api/v1/leaderboard")["entries"].as_array().unwrap().is_empty());
    }

    #[test]
    fn events_stream_is_served_as_sse() {
        let db = TestDb::new();
        let c = client(&db);
        // no events: the stream would stay open, so only check that it is routed with the right type
        let doc = get_json(&c, "/api-docs/openapi.json");
        assert!(doc["paths"]["/api/v1/events"]["get"].is_object());
        let rocket = c.rocket();
        assert!(rocket.routes().any(|r| r.uri.path() == "/api/v1/events"));
    }

    #[test]
    fn play_rejects_invalid_id() {
        let db = TestDb::new();
        let c = client(&db);
        assert_eq!(c.post("/api/v1/play/abc").dispatch().status(), Status::UnprocessableEntity);
        assert_eq!(c.get("/api/v1/play/1").dispatch().status(), Status::NotFound);
    }
    // --- admin controls, limits ---------------------------------------------

    fn admin_header() -> rocket::http::Header<'static> {
        rocket::http::Header::new(crate::uploads::ADMIN_HEADER, crate::test_util::TEST_ADMIN_SECRET)
    }

    #[test]
    fn the_old_open_shutdown_route_is_gone() {
        let db = TestDb::new();
        let c = client(&db);
        assert_eq!(c.get("/api/v1/shutdown").dispatch().status(), Status::NotFound);
        assert_eq!(c.post("/api/v1/admin/shutdown").dispatch().status(), Status::Unauthorized);
        assert_eq!(c.get("/api/v1/admin/shutdown").header(admin_header()).dispatch().status(), Status::NotFound, "POST only");
    }

    #[test]
    fn admins_pause_and_resume_playback() {
        let db = TestDb::new();
        db.seed(2);
        let c = playing_client(&db);
        let mut controls = c.rocket().state::<crate::events::Events>().unwrap().subscribe_control();

        assert_eq!(c.post("/api/v1/admin/pause").dispatch().status(), Status::Unauthorized);
        let r = c.post("/api/v1/admin/pause").header(admin_header()).dispatch();
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.into_json::<Value>().unwrap()["paused"], true);
        assert_eq!(controls.try_recv().unwrap().paused, true);
        assert_eq!(get_json(&c, "/api/v1/status")["paused"], true);

        // paused: nothing is queued, and the answer says why
        let r = c.post("/api/v1/play/1").dispatch();
        assert_eq!(r.status(), Status::ServiceUnavailable);
        assert_eq!(r.into_json::<Value>().unwrap()["error"], "paused");
        let r = c.post("/api/v1/treff/play/1?room=p").dispatch();
        assert_eq!(r.status(), Status::ServiceUnavailable);
        assert_eq!(r.into_json::<Value>().unwrap()["error"], "paused");

        // pausing twice announces nothing new
        assert_eq!(c.post("/api/v1/admin/pause").header(admin_header()).dispatch().status(), Status::Ok);
        assert!(controls.try_recv().is_err());

        let r = c.post("/api/v1/admin/resume").header(admin_header()).dispatch();
        assert_eq!(r.into_json::<Value>().unwrap()["paused"], false);
        assert_eq!(controls.try_recv().unwrap().paused, false);
        assert_eq!(c.post("/api/v1/play/1").dispatch().status(), Status::Ok);
    }

    #[test]
    fn admins_mix_the_volumes() {
        let db = TestDb::new();
        let c = client(&db);
        assert_eq!(c.get("/api/v1/admin/mixer").dispatch().status(), Status::Unauthorized);
        assert_eq!(get_json_admin(&c, "/api/v1/admin/mixer"), serde_json::json!({"master": 100, "sounds": 100, "music": null, "duck": null}));
        let put = |body: &str| c.put("/api/v1/admin/mixer").header(admin_header()).header(ContentType::JSON).body(body.to_string()).dispatch();
        let r = put(r#"{"master": 70, "sounds": 40, "music": 10}"#);
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.into_json::<Value>().unwrap(), serde_json::json!({"master": 70, "sounds": 40, "music": null, "duck": null}),
                   "no party mode: no music");
        assert_eq!(put(r#"{"sounds": 101}"#).status(), Status::UnprocessableEntity);
        assert_eq!(put(r#"{"master": 50}"#).into_json::<Value>().unwrap()["sounds"], 40, "left out = unchanged");
        let control = c.rocket().state::<Arc<Control>>().unwrap();
        assert!((control.sound_gain() - 0.2).abs() < 1e-6);
        // kept over a restart
        drop(c);
        let c = client(&db);
        assert_eq!(get_json_admin(&c, "/api/v1/admin/mixer")["sounds"], 40);
    }

    fn get_json_admin(c: &Client, uri: &str) -> Value {
        c.get(uri.to_string()).header(admin_header()).dispatch().into_json().unwrap()
    }

    #[test]
    fn admins_change_the_ticker_texts() {
        let db = TestDb::new();
        let c = client(&db);
        assert_eq!(get_json(&c, "/api/v1/ticker")["lines"][0], "LAUTSPRECHER AN, RECHNER AN");
        let mut rx = c.rocket().state::<crate::events::Events>().unwrap().subscribe_ticker();
        let put = |body: &str, admin: bool| {
            let mut r = c.put("/api/v1/admin/ticker").header(ContentType::JSON).body(body.to_string());
            if admin { r = r.header(admin_header()); }
            r.dispatch().status()
        };
        assert_eq!(put(r#"{"lines": ["x"]}"#, false), Status::Unauthorized);
        assert_eq!(put(r#"{"lines": ["Bier ist kalt", "Pizza um 22 Uhr"]}"#, true), Status::Ok);
        assert_eq!(rx.try_recv().unwrap().lines, ["Bier ist kalt", "Pizza um 22 Uhr"]);
        assert_eq!(get_json(&c, "/api/v1/ticker")["lines"][1], "Pizza um 22 Uhr");
        // kept over a restart
        drop(c);
        let c = client(&db);
        assert_eq!(get_json(&c, "/api/v1/ticker")["lines"][0], "Bier ist kalt");
    }

    #[test]
    fn admin_shutdown_stops_the_server() {
        let db = TestDb::new();
        let c = client(&db);
        assert_eq!(c.post("/api/v1/admin/shutdown").header(admin_header()).dispatch().status(), Status::Accepted);
    }

    #[test]
    fn plays_are_limited_per_client() {
        let db = TestDb::new();
        db.seed(2);
        let port = start_broker(db.dir.path());
        let mut conf = test_config(&db.uri, db.dir.path().join("sounds"), port, "test/queue");
        conf.limits = Some(crate::config::Limits { play_interval_ms: 400, ..Default::default() });
        let c = Client::tracked(rocket_for(&db.uri, conf)).unwrap();
        let mut ok = false;
        for _ in 0..50 { // the publisher connects in the background
            if c.post("/api/v1/play/1").dispatch().status() == Status::Ok { ok = true; break; }
            std::thread::sleep(Duration::from_millis(450));
        }
        assert!(ok);
        let r = c.post("/api/v1/play/2").dispatch();
        assert_eq!(r.status(), Status::TooManyRequests);
        assert_eq!(r.into_json::<Value>().unwrap()["error"], "too_many");
        std::thread::sleep(Duration::from_millis(450));
        assert_eq!(c.post("/api/v1/play/2").dispatch().status(), Status::Ok);
    }

    /// Rocket would read the client address from X-Real-IP; a client could then use a
    /// new "address" for every request and never hit a limit.
    #[test]
    fn rate_limits_ignore_a_faked_client_address() {
        let db = TestDb::new();
        let c = client(&db);
        let post = |fake: &str| c.post("/api/v1/leaderboard/jumprun").header(ContentType::JSON)
            .header(nick("Anna")).header(rocket::http::Header::new("X-Real-IP", fake.to_string()))
            .body(r#"{"points":10,"seconds":20}"#).dispatch().status();
        assert_eq!(post("10.1.1.1"), Status::Ok);
        assert_eq!(post("10.2.2.2"), Status::TooManyRequests, "same client, other header");
    }

    #[test]
    fn a_configured_proxy_header_is_trusted() {
        let db = TestDb::new();
        let mut conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "test/queue");
        conf.api = Some(toml::from_str("ip_header = \"X-Forwarded-For\"").unwrap());
        let c = Client::tracked(rocket_for(&db.uri, conf)).unwrap();
        let post = |client: &str| c.post("/api/v1/leaderboard/jumprun").header(ContentType::JSON)
            .header(nick("Anna")).header(rocket::http::Header::new("X-Forwarded-For", client.to_string()))
            .body(r#"{"points":10,"seconds":20}"#).dispatch().status();
        assert_eq!(post("10.1.1.1"), Status::Ok);
        assert_eq!(post("10.2.2.2"), Status::Ok, "another client behind the proxy");
        assert_eq!(post("10.2.2.2"), Status::TooManyRequests);
    }

    #[test]
    fn wrong_admin_secrets_lock_the_client_out() {
        let db = TestDb::new();
        let mut conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "test/queue");
        conf.limits = Some(crate::config::Limits { admin_max_failures: 3, admin_lock_secs: 1, ..Default::default() });
        let c = Client::tracked(rocket_for(&db.uri, conf)).unwrap();
        let check = |secret: Option<&str>| {
            let mut r = c.get("/api/v1/admin/check");
            if let Some(s) = secret { r = r.header(rocket::http::Header::new(crate::uploads::ADMIN_HEADER, s.to_string())); }
            r.dispatch().status()
        };
        let good = Some(crate::test_util::TEST_ADMIN_SECRET);
        // requests without a secret are refused but are no guesses
        for _ in 0..5 { assert_eq!(check(None), Status::Unauthorized); }
        assert_eq!(check(good), Status::NoContent);
        for _ in 0..3 { assert_eq!(check(Some("guess")), Status::Unauthorized); }
        assert_eq!(check(Some("guess")), Status::TooManyRequests);
        assert_eq!(check(good), Status::TooManyRequests, "locked, even with the right secret");
        std::thread::sleep(Duration::from_millis(1100));
        assert_eq!(check(good), Status::NoContent);
    }
}
