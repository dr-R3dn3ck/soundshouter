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
use rocket::serde::{Serialize};
use crate::queue::{self, QueuePublisher};

use utoipa::{OpenApi};
use utoipa_swagger_ui::SwaggerUi;

use crate::db::{Db, load_sounds, load_categories, load_subcategories};

#[derive(Serialize)]
struct Health {
    status: String
}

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

#[get("/")]
fn index() -> Result<Json<Health>, AppError> {
    Ok(Json(Health{ status: "ok".to_string() }))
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
        ("id" = u32, description="sound id", minimum = 1, example = json!(1))
    ),
    responses(
        (status = OK, description = "Put a sound into the play queue"),
        (status = 503, description = "Couldn't put the sound in queue")
    )
)]
#[post("/play/<id>")]
async fn play(id: u32, queue: &rocket::State<QueuePublisher>) -> Result<Json<u32>, AppError> {
    queue.publish(id).await
        .map_err(|e| AppError::QueueError(format!("could not queue sound {}: {}", id, e)))?;
    Ok(id.into())
}

use rocket::Shutdown;
use crate::config::init_app;

#[get("/shutdown")]
fn shutdown(shutdown: Shutdown) -> &'static str {
    shutdown.notify();
    "Shutting down..."
}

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
        .and_then(ContentType::from_extension)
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

#[rocket::main]
pub async fn run_api() -> Result<(), rocket::Error> {
    #[derive(OpenApi)]
    #[openapi(
        info(description = "sounds"),
        paths(sounds, categories, subcategories, play),
        components(schemas(Category, SubCategory, Sound))
    )]
    struct ApiDoc;

    // load config again (because rocket::main cannot have parameters)
    let (_dirs, conf) = init_app().expect("failed to init app");

    rocket::build()
        .attach(Db::fairing())
        .manage(conf)
        .attach(queue::fairing())
        .mount("/api/v1", routes![
            index, sounds, categories, subcategories, play, shutdown])
        .mount("/", routes![web_app])
        .mount(
            "/",
            SwaggerUi::new("/swagger-ui/<_..>")
                .url("/api-docs/openapi.json", ApiDoc::openapi()),
        )
        .launch()
        .await?;

    Ok(())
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
        #[derive(OpenApi)]
        #[openapi(paths(sounds, categories, subcategories, play),
                  components(schemas(Category, SubCategory, Sound)))]
        struct ApiDoc;

        let figment = rocket::Config::figment()
            .merge(("databases.soundshouter.url", db_uri))
            .merge(("databases.soundshouter.timeout", 5))
            .merge(("log_level", "off"));
        rocket::custom(figment)
            .attach(Db::fairing())
            .manage(conf)
            .attach(queue::fairing())
            .mount("/api/v1", routes![index, sounds, categories, subcategories, play, shutdown])
            .mount("/", routes![web_app])
            .mount("/", SwaggerUi::new("/swagger-ui/<_..>").url("/api-docs/openapi.json", ApiDoc::openapi()))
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
        assert_eq!(get_json(&client(&db), "/api/v1/"), serde_json::json!({"status": "ok"}));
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
        assert_eq!(paths, ["/api/v1/categories", "/api/v1/play/{id}", "/api/v1/sounds", "/api/v1/subcategories"]);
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

    #[test]
    fn play_rejects_invalid_id() {
        let db = TestDb::new();
        let c = client(&db);
        assert_eq!(c.post("/api/v1/play/abc").dispatch().status(), Status::UnprocessableEntity);
        assert_eq!(c.get("/api/v1/play/1").dispatch().status(), Status::NotFound);
    }
}
