//! HTTP API of the party mode (`/api/v1/party/...`, admin under `/api/v1/admin/party/...`).

use std::net::IpAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use log::{error, info};
use rocket::http::Status;
use rocket::request::Request;
use rocket::response::content::RawHtml;
use rocket::serde::json::Json;
use rocket::serde::{Deserialize, Serialize};
use rocket::{delete, get, post, put, State};
use utoipa::ToSchema;

use super::engine::{Command, NowState};
use super::secrets;
use super::store::{self, Entry, Requested, StoreError};
use super::{Party, ProviderError, ProviderStatus, SearchPage};
use crate::db::Db;
use crate::events::Events;
use crate::leaderboard::{Limiter, Nick};
use crate::uploads::Admin;

/// The party state managed by Rocket; None if party mode is off.
pub struct PartyHandle(pub Option<Arc<Party>>);

impl PartyHandle {
    fn get(&self) -> Result<&Arc<Party>, PartyError> { self.0.as_ref().ok_or(PartyError::Disabled) }
}

const MAX_QUERY: usize = 100;
const HISTORY_LIMIT: i64 = 500;

// ---------------------------------------------------------------------------
// errors

#[derive(Debug, PartialEq)]
pub enum PartyError {
    Disabled,
    BadNick,
    Invalid(String),
    NotFound,
    TooManyOpen(u32),
    TooFast,
    /// the music service does not answer or refused
    Provider(String),
    /// credentials or account missing
    NotConfigured(String),
    Internal(String),
}

impl From<ProviderError> for PartyError {
    fn from(e: ProviderError) -> Self {
        match e {
            ProviderError::NotFound => PartyError::NotFound,
            ProviderError::NotConfigured(m) => PartyError::NotConfigured(m),
            ProviderError::Unavailable(m) | ProviderError::Failed(m) => PartyError::Provider(m),
        }
    }
}

impl From<StoreError> for PartyError {
    fn from(e: StoreError) -> Self {
        match e {
            StoreError::NotFound => PartyError::NotFound,
            StoreError::TooManyOpen(n) => PartyError::TooManyOpen(n),
            StoreError::Db(m) => PartyError::Internal(m),
        }
    }
}

impl<'r> rocket::response::Responder<'r, 'static> for PartyError {
    fn respond_to(self, req: &'r Request<'_>) -> rocket::response::Result<'static> {
        let (status, code, msg) = match self {
            PartyError::Disabled => (Status::NotFound, "disabled", "Der Party-Modus ist aus.".to_string()),
            PartyError::BadNick => (Status::BadRequest, "nick", "Ohne gültigen Nickname geht das nicht.".to_string()),
            PartyError::Invalid(m) => (Status::UnprocessableEntity, "invalid", m),
            PartyError::NotFound => (Status::NotFound, "not_found", "Den Song gibt es nicht (mehr).".to_string()),
            PartyError::TooManyOpen(n) => (Status::Conflict, "too_many_open",
                format!("Du hast schon {} offene Wünsche. Warte, bis einer davon gelaufen ist.", n)),
            PartyError::TooFast => (Status::TooManyRequests, "too_many", "Zu schnell, bitte kurz warten.".to_string()),
            PartyError::Provider(m) => {
                log::warn!("party: music service: {}", m);
                (Status::BadGateway, "provider", "Der Musikdienst antwortet gerade nicht.".to_string())
            }
            PartyError::NotConfigured(m) => (Status::ServiceUnavailable, "not_configured", m),
            PartyError::Internal(m) => {
                error!("party: {}", m);
                (Status::InternalServerError, "internal", "Interner Fehler.".to_string())
            }
        };
        rocket::response::Response::build_from(
            Json(serde_json::json!({ "error": code, "message": msg })).respond_to(req)?)
            .status(status)
            .ok()
    }
}

fn throttle(limiter: &Limiter, ip: Option<IpAddr>, what: &'static str, ms: u64) -> Result<(), PartyError> {
    if limiter.allow(ip, what, Duration::from_millis(ms), Instant::now()) { Ok(()) } else { Err(PartyError::TooFast) }
}

async fn run_db<T: Send + 'static>(db: &Db, f: impl FnOnce(&mut diesel::SqliteConnection) -> Result<T, StoreError> + Send + 'static) -> Result<T, PartyError> {
    db.run(f).await.map_err(PartyError::from)
}

// ---------------------------------------------------------------------------
// guests

/// Everything the party view needs.
#[derive(Serialize, ToSchema, Debug)]
pub struct PartyState {
    pub enabled: bool,
    /// spotify, cider or demo
    pub provider: Option<String>,
    pub provider_label: Option<String>,
    pub now: Option<NowState>,
    /// the request that is playing (who asked for it)
    pub playing: Option<Entry>,
    pub queue: Vec<Entry>,
    pub max_open_per_nick: u32,
    /// open requests of `?me=`
    pub my_open: i64,
    /// an admin stopped the music
    pub stopped: bool,
    /// downvotes that vote a song out (0 = off)
    pub downvote_threshold: u32,
    /// a playing song is voted out only after this many seconds
    pub min_play_secs: u32,
}

#[utoipa::path(get, path = "/api/v1/party",
    params(("me" = Option<String>, Query, description = "nickname: marks the own votes and counts the open requests")),
    responses((status = OK, description = "Party state (`enabled: false` if party mode is off)", body = PartyState)))]
#[get("/party?<me>")]
pub async fn party_state(handle: &State<PartyHandle>, db: Db, me: Option<String>) -> Result<Json<PartyState>, PartyError> {
    let Some(party) = handle.0.as_ref() else {
        return Ok(Json(PartyState { enabled: false, provider: None, provider_label: None, now: None, playing: None,
                                    queue: vec![], max_open_per_nick: 0, my_open: 0, stopped: false,
                                    downvote_threshold: 0, min_play_secs: 0 }));
    };
    let me = me.and_then(|m| crate::leaderboard::clean_nick(&m)).unwrap_or_default();
    let (queue, playing, my_open) = run_db(&db, move |c| {
        Ok((store::queue(c, &me)?, store::playing(c, &me)?, if me.is_empty() { 0 } else { store::open_requests(c, &me)? }))
    }).await?;
    Ok(Json(PartyState {
        enabled: true,
        provider: Some(party.provider.id().to_string()),
        provider_label: Some(party.provider.label().to_string()),
        now: Some(party.now.lock().unwrap().clone()),
        playing, queue,
        max_open_per_nick: party.conf.max_open_per_nick,
        my_open,
        stopped: party.is_stopped(),
        downvote_threshold: party.downvote_threshold(),
        min_play_secs: super::engine::MIN_PLAY_MS / 1000,
    }))
}

#[utoipa::path(get, path = "/api/v1/party/search",
    params(("q" = String, Query, description = "search text"), ("offset" = Option<u32>, Query, description = "offset of the page")),
    responses((status = OK, description = "Songs of the music service, 10 per page", body = SearchPage),
              (status = 429, description = "Too many searches"), (status = 502, description = "Music service not reachable"),
              (status = 503, description = "Credentials missing")))]
#[get("/party/search?<q>&<offset>")]
pub async fn search(handle: &State<PartyHandle>, q: &str, offset: Option<u32>, ip: Option<IpAddr>,
                    limiter: &State<Limiter>) -> Result<Json<SearchPage>, PartyError> {
    let party = handle.get()?;
    let q: String = q.chars().filter(|c| !c.is_control()).take(MAX_QUERY).collect::<String>().trim().to_string();
    if q.is_empty() { return Err(PartyError::Invalid("Suchbegriff fehlt.".into())); }
    throttle(limiter, ip, "party-search", party.conf.search_interval_ms)?;
    Ok(Json(party.search(&q, offset.unwrap_or(0).min(1000)).await?))
}

#[utoipa::path(get, path = "/api/v1/party/album",
    params(("uri" = String, Query, description = "album uri from the search")),
    responses((status = OK, description = "The album and its songs", body = super::AlbumPage),
              (status = 404, description = "Unknown album"), (status = 429, description = "Too many requests")))]
#[get("/party/album?<uri>")]
pub async fn album(handle: &State<PartyHandle>, uri: &str, ip: Option<IpAddr>, limiter: &State<Limiter>) -> Result<Json<super::AlbumPage>, PartyError> {
    let party = handle.get()?;
    throttle(limiter, ip, "party-search", party.conf.search_interval_ms)?;
    Ok(Json(party.album(&super::clip(uri, 200)).await?))
}

#[utoipa::path(get, path = "/api/v1/party/artist",
    params(("uri" = String, Query, description = "artist uri from the search")),
    responses((status = OK, description = "The artist with albums and songs", body = super::ArtistPage),
              (status = 404, description = "Unknown artist"), (status = 429, description = "Too many requests")))]
#[get("/party/artist?<uri>")]
pub async fn artist(handle: &State<PartyHandle>, uri: &str, ip: Option<IpAddr>, limiter: &State<Limiter>) -> Result<Json<super::ArtistPage>, PartyError> {
    let party = handle.get()?;
    throttle(limiter, ip, "party-search", party.conf.search_interval_ms)?;
    Ok(Json(party.artist(&super::clip(uri, 200)).await?))
}

#[derive(Deserialize, ToSchema, Debug)]
pub struct RequestBody {
    /// uri of a song from the search
    pub uri: String,
}

#[utoipa::path(post, path = "/api/v1/party/requests", request_body = RequestBody,
    params(("X-Nick" = String, Header, description = "percent-encoded nickname (required)")),
    responses((status = OK, description = "Requested; `duplicate`: it was queued already and the request counted as a vote", body = Requested),
              (status = 400, description = "No valid nickname"), (status = 404, description = "Unknown song"),
              (status = 409, description = "Too many open requests of this nickname"), (status = 429, description = "Too fast")))]
#[post("/party/requests", data = "<body>")]
pub async fn request(handle: &State<PartyHandle>, db: Db, nick: Nick, body: Json<RequestBody>, ip: Option<IpAddr>,
                     limiter: &State<Limiter>, events: &State<Events>) -> Result<Json<Requested>, PartyError> {
    let party = handle.get()?.clone();
    let nick = nick.0.ok_or(PartyError::BadNick)?;
    let uri = body.uri.trim().to_string();
    if !party.provider.accepts(&uri) || uri.len() > 200 {
        return Err(PartyError::Invalid("Das ist kein Song dieses Musikdienstes.".into()));
    }
    throttle(limiter, ip, "party", party.conf.request_interval_ms)?;
    let track = party.lookup(&uri).await?;
    let (provider, max) = (party.provider.id(), party.conf.max_open_per_nick);
    let n = nick.clone();
    let r = run_db(&db, move |c| store::request(c, provider, &track, &n, max)).await?;
    info!("party: {} requested {} ({})", nick, uri, if r.duplicate { "vote" } else { "new" });
    events.party("queue");
    party.wake.notify_one();
    Ok(Json(r))
}

#[utoipa::path(post, path = "/api/v1/party/requests/{id}/vote",
    params(("id" = i32, Path, description = "request id"), ("X-Nick" = String, Header, description = "percent-encoded nickname (required)")),
    responses((status = 204, description = "Voted (also if voted already)"), (status = 400, description = "No valid nickname"),
              (status = 404, description = "Not in the queue"), (status = 429, description = "Too fast")))]
#[post("/party/requests/<id>/vote")]
pub async fn vote(handle: &State<PartyHandle>, db: Db, nick: Nick, id: i32, ip: Option<IpAddr>,
                  limiter: &State<Limiter>, events: &State<Events>) -> Result<Status, PartyError> {
    let party = handle.get()?;
    let nick = nick.0.ok_or(PartyError::BadNick)?;
    throttle(limiter, ip, "party-vote", party.conf.request_interval_ms / 4)?;
    if run_db(&db, move |c| store::vote(c, id, &nick)).await? { events.party("queue"); }
    Ok(Status::NoContent)
}

#[utoipa::path(post, path = "/api/v1/party/requests/{id}/downvote",
    params(("id" = i32, Path, description = "request id"), ("X-Nick" = String, Header, description = "percent-encoded nickname (required)")),
    responses((status = OK, description = "Voted against it (replaces a vote for it); enough downvotes vote a queued song out, a playing one after two minutes", body = store::Downvoted),
              (status = 400, description = "No valid nickname"), (status = 404, description = "Not queued or playing"), (status = 429, description = "Too fast")))]
#[post("/party/requests/<id>/downvote")]
pub async fn downvote(handle: &State<PartyHandle>, db: Db, nick: Nick, id: i32, ip: Option<IpAddr>,
                      limiter: &State<Limiter>, events: &State<Events>) -> Result<Json<store::Downvoted>, PartyError> {
    let party = handle.get()?;
    let nick = nick.0.ok_or(PartyError::BadNick)?;
    throttle(limiter, ip, "party-vote", party.conf.request_interval_ms / 4)?;
    let threshold = party.downvote_threshold();
    let n = nick.clone();
    let r = run_db(&db, move |c| store::downvote(c, id, &n, threshold)).await?;
    if r.removed { info!("party: request {} voted out of the queue", id); }
    events.party("queue");
    party.wake.notify_one();
    Ok(Json(r))
}

#[utoipa::path(delete, path = "/api/v1/party/requests/{id}/vote",
    params(("id" = i32, Path, description = "request id"), ("X-Nick" = String, Header, description = "percent-encoded nickname (required)")),
    responses((status = 204, description = "Vote taken back"), (status = 400, description = "No valid nickname"),
              (status = 404, description = "Not in the queue")))]
#[delete("/party/requests/<id>/vote")]
pub async fn unvote(handle: &State<PartyHandle>, db: Db, nick: Nick, id: i32, ip: Option<IpAddr>,
                    limiter: &State<Limiter>, events: &State<Events>) -> Result<Status, PartyError> {
    let party = handle.get()?;
    let nick = nick.0.ok_or(PartyError::BadNick)?;
    throttle(limiter, ip, "party-vote", party.conf.request_interval_ms / 4)?;
    if run_db(&db, move |c| store::unvote(c, id, &nick)).await? { events.party("queue"); }
    Ok(Status::NoContent)
}

#[utoipa::path(get, path = "/api/v1/party/history",
    responses((status = OK, description = "Played requests, oldest first (max. 500)", body = [Entry])))]
#[get("/party/history")]
pub async fn history(handle: &State<PartyHandle>, db: Db) -> Result<Json<Vec<Entry>>, PartyError> {
    handle.get()?;
    Ok(Json(run_db(&db, |c| Ok(store::history(c, HISTORY_LIMIT)?)).await?))
}

// ---------------------------------------------------------------------------
// admin

#[derive(Serialize, ToSchema, Debug)]
pub struct AdminPartyState {
    pub provider: String,
    pub provider_label: String,
    pub status: ProviderStatus,
    /// names of the stored credentials (never their values)
    pub stored: Vec<String>,
    /// credentials this provider uses
    pub credentials: Vec<String>,
    /// a Spotify account is connected (for "save as playlist")
    pub account: bool,
    /// redirect URI to register in the Spotify developer app
    pub redirect_uri: Option<String>,
    pub can_export: bool,
    /// played when nobody requested anything
    pub fallback_playlist: Option<super::Playlist>,
    /// playlists added for the fallback music (one of them is `fallback_playlist`)
    pub saved_playlists: Vec<super::Playlist>,
    pub duck_percent: u8,
    pub max_open_per_nick: u32,
    /// an admin stopped the music
    pub stopped: bool,
    /// downvotes that vote a song out (0 = off)
    pub downvote_threshold: u32,
    /// the service may play on by itself without requests and fallback
    pub autoplay: bool,
    /// the Soloist process soundshouter runs (Spotify with `soloist_start`)
    pub player: Option<super::soloist_proc::PlayerProcess>,
}

fn credentials_for(provider: &str) -> Vec<String> {
    match provider {
        "spotify" => vec![secrets::SOLOIST_API_KEY.into(), secrets::SPOTIFY_CLIENT_ID.into(), secrets::SPOTIFY_CLIENT_SECRET.into()],
        "cider" => vec![secrets::CIDER_APP_TOKEN.into()],
        _ => vec![],
    }
}

fn redirect_uri(party: &Party, rocket_conf: &rocket::Config) -> String {
    party.conf.spotify_redirect_uri.clone().filter(|u| !u.trim().is_empty()).unwrap_or_else(||
        format!("http://127.0.0.1:{}/api/v1/party/spotify/callback", rocket_conf.port))
}

#[utoipa::path(get, path = "/api/v1/admin/party",
    responses((status = OK, description = "Party settings and the state of the music service", body = AdminPartyState),
              (status = 401, description = "Wrong secret"), (status = 404, description = "Party mode is off")),
    security(("admin_secret" = [])))]
#[get("/admin/party")]
pub async fn admin_state(_admin: Admin, handle: &State<PartyHandle>, rocket_conf: &rocket::Config) -> Result<Json<AdminPartyState>, PartyError> {
    let party = handle.get()?.clone();
    let p = party.clone();
    let stored = rocket::tokio::task::spawn_blocking(move || p.secrets.stored()).await.unwrap_or_default();
    let spotify = party.provider.id() == "spotify";
    // added playlists without a name (older versions): look them up once more
    for p in party.saved_playlists().into_iter().filter(|p| p.name == p.uri) {
        if let Ok(found) = party.provider.playlist(&p.uri).await {
            if found.name != found.uri { party.learn_playlist(&found); }
        }
    }
    Ok(Json(AdminPartyState {
        provider: party.provider.id().into(),
        provider_label: party.provider.label().into(),
        status: party.provider.status().await,
        account: stored.iter().any(|s| s == secrets::SPOTIFY_REFRESH_TOKEN),
        stored,
        credentials: credentials_for(party.provider.id()),
        redirect_uri: spotify.then(|| redirect_uri(&party, rocket_conf)),
        can_export: spotify,
        fallback_playlist: party.fallback(),
        saved_playlists: party.saved_playlists(),
        duck_percent: party.duck_percent(),
        max_open_per_nick: party.conf.max_open_per_nick,
        stopped: party.is_stopped(),
        downvote_threshold: party.downvote_threshold(),
        autoplay: party.autoplay(),
        player: party.provider.player_process(),
    }))
}

#[utoipa::path(put, path = "/api/v1/admin/party/credentials",
    request_body(content = Object, description = "name → value, e.g. {\"spotify_client_id\": \"...\"}; an empty value deletes"),
    responses((status = 204, description = "Stored encrypted"), (status = 401, description = "Wrong secret"),
              (status = 422, description = "Unknown name or invalid value")),
    security(("admin_secret" = [])))]
#[put("/admin/party/credentials", data = "<body>")]
pub async fn set_credentials(_admin: Admin, handle: &State<PartyHandle>,
                             body: Json<std::collections::HashMap<String, String>>) -> Result<Status, PartyError> {
    let party = handle.get()?.clone();
    let allowed = credentials_for(party.provider.id());
    let mut values = Vec::new();
    for (name, value) in body.into_inner() {
        if !allowed.contains(&name) { return Err(PartyError::Invalid(format!("Unbekannter Eintrag: {}", name))); }
        let v = value.trim().to_string();
        if v.len() > 500 || v.chars().any(|c| c.is_control() || c.is_whitespace()) {
            return Err(PartyError::Invalid(format!("{}: ungültiger Wert", name)));
        }
        values.push((name, v));
    }
    let names: Vec<String> = values.iter().map(|(n, _)| n.clone()).collect();
    let p = party.clone();
    rocket::tokio::task::spawn_blocking(move || {
        for (name, v) in &values {
            p.secrets.set(name, v)?;
            // other app: the connected account belongs to the old one
            if name == secrets::SPOTIFY_CLIENT_ID { p.secrets.set(secrets::SPOTIFY_REFRESH_TOKEN, "")?; }
        }
        Ok::<_, diesel::result::Error>(())
    }).await.map_err(|e| PartyError::Internal(e.to_string()))?.map_err(|e| PartyError::Internal(e.to_string()))?;
    if let Some(web) = &party.spotify { web.forget_tokens(); }
    if names.iter().any(|n| n == secrets::SOLOIST_API_KEY) { party.provider.restart_player(); }
    info!("party: credentials changed by an admin");
    Ok(Status::NoContent)
}

#[utoipa::path(post, path = "/api/v1/admin/party/skip",
    responses((status = 204, description = "The song is skipped"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = [])))]
#[post("/admin/party/skip")]
pub fn skip(_admin: Admin, handle: &State<PartyHandle>) -> Result<Status, PartyError> {
    handle.get()?.command(Command::Skip);
    Ok(Status::NoContent)
}

#[utoipa::path(get, path = "/api/v1/admin/party/playlists",
    params(("q" = Option<String>, Query, description = "search text; without: the playlists of the connected account")),
    responses((status = OK, description = "Playlists for the fallback music", body = [super::Playlist]), (status = 401, description = "Wrong secret"),
              (status = 503, description = "No account connected / credentials missing")),
    security(("admin_secret" = [])))]
#[get("/admin/party/playlists?<q>")]
pub async fn playlists(_admin: Admin, handle: &State<PartyHandle>, q: Option<&str>) -> Result<Json<Vec<super::Playlist>>, PartyError> {
    let party = handle.get()?;
    let q = q.map(|q| super::clip(q, 100));
    let list = party.provider.playlists(q.as_deref()).await?;
    party.remember_playlists(&list);
    Ok(Json(list))
}

#[derive(Deserialize, ToSchema, Debug)]
pub struct FallbackBody {
    /// playlist URI or link; empty = no fallback music
    pub playlist: String,
    /// false: only add it to the list, do not play it (default true)
    #[serde(default)]
    pub activate: Option<bool>,
}

#[utoipa::path(put, path = "/api/v1/admin/party/fallback", request_body = FallbackBody,
    responses((status = OK, description = "Fallback playlist set (plays at once if no request plays); null = none", body = Option<super::Playlist>),
              (status = 401, description = "Wrong secret"), (status = 422, description = "Not a playlist of this music service")),
    security(("admin_secret" = [])))]
#[put("/admin/party/fallback", data = "<body>")]
pub async fn set_fallback(_admin: Admin, handle: &State<PartyHandle>, body: Json<FallbackBody>) -> Result<Json<Option<super::Playlist>>, PartyError> {
    let party = handle.get()?;
    let input = body.playlist.trim();
    if input.is_empty() {
        party.set_fallback(None);
        info!("party: fallback playlist removed by an admin");
        return Ok(Json(None));
    }
    // an added playlist is taken as it is, else the service looks it up
    let saved = party.saved_playlists().into_iter().find(|p| p.uri == input && p.name != p.uri)
        .or_else(|| party.known_playlist(input));
    let p = match saved {
        Some(p) => p,
        None => party.provider.playlist(input).await
            .map_err(|_| PartyError::Invalid("Das ist keine Playlist dieses Musikdienstes (URI oder Link einfügen).".into()))?,
    };
    if body.activate == Some(false) {
        info!("party: playlist {} ({}) added by an admin", p.name, p.uri);
        party.save_playlist(p.clone());
        return Ok(Json(Some(p)));
    }
    info!("party: fallback playlist {} ({}) set by an admin", p.name, p.uri);
    party.set_fallback(Some(p.clone()));
    Ok(Json(Some(p)))
}

#[utoipa::path(delete, path = "/api/v1/admin/party/playlists/saved",
    params(("uri" = String, Query, description = "playlist uri")),
    responses((status = 204, description = "Forgotten (if it was active: no fallback music any more)"), (status = 401, description = "Wrong secret"),
              (status = 404, description = "Not in the list")),
    security(("admin_secret" = [])))]
#[delete("/admin/party/playlists/saved?<uri>")]
pub fn remove_saved_playlist(_admin: Admin, handle: &State<PartyHandle>, uri: &str) -> Result<Status, PartyError> {
    if handle.get()?.remove_saved_playlist(uri) { Ok(Status::NoContent) } else { Err(PartyError::NotFound) }
}

#[derive(Deserialize, ToSchema, Debug)]
pub struct PartySettings {
    /// downvotes that vote a song out (0 = off, max. 100)
    pub downvote_threshold: Option<u32>,
    /// without requests and fallback the service plays on by itself (Spotify autoplay)
    pub autoplay: Option<bool>,
}

#[utoipa::path(put, path = "/api/v1/admin/party/settings", request_body = PartySettings,
    responses((status = 204, description = "Changed (kept over restarts)"), (status = 401, description = "Wrong secret"),
              (status = 422, description = "Value too large")),
    security(("admin_secret" = [])))]
#[put("/admin/party/settings", data = "<body>")]
pub fn settings(_admin: Admin, handle: &State<PartyHandle>, body: Json<PartySettings>, events: &State<Events>) -> Result<Status, PartyError> {
    let party = handle.get()?;
    if let Some(t) = body.downvote_threshold {
        if t > 100 { return Err(PartyError::Invalid("Höchstens 100.".into())); }
        party.set_downvote_threshold(t);
        events.party("status");
    }
    if let Some(a) = body.autoplay { party.set_autoplay(a); }
    Ok(Status::NoContent)
}

#[utoipa::path(post, path = "/api/v1/admin/party/stop",
    responses((status = 204, description = "Music stopped (requests still queue up)"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = [])))]
#[post("/admin/party/stop")]
pub fn stop(_admin: Admin, handle: &State<PartyHandle>, events: &State<Events>) -> Result<Status, PartyError> {
    if handle.get()?.set_stopped(true) {
        info!("party: music stopped by an admin");
        events.party("now");
    }
    Ok(Status::NoContent)
}

#[utoipa::path(post, path = "/api/v1/admin/party/play",
    responses((status = 204, description = "Music started again: paused music resumes, else the next request plays"),
              (status = 401, description = "Wrong secret")),
    security(("admin_secret" = [])))]
#[post("/admin/party/play")]
pub fn play(_admin: Admin, handle: &State<PartyHandle>, events: &State<Events>) -> Result<Status, PartyError> {
    if handle.get()?.set_stopped(false) {
        info!("party: music started by an admin");
        events.party("now");
    }
    Ok(Status::NoContent)
}

#[utoipa::path(post, path = "/api/v1/admin/party/player/restart",
    responses((status = 204, description = "The player (Soloist) is restarted"), (status = 401, description = "Wrong secret"),
              (status = 422, description = "soundshouter does not run the player")),
    security(("admin_secret" = [])))]
#[post("/admin/party/player/restart")]
pub fn restart_player(_admin: Admin, handle: &State<PartyHandle>) -> Result<Status, PartyError> {
    if handle.get()?.provider.restart_player() { Ok(Status::NoContent) }
    else { Err(PartyError::Invalid("Der Soundshouter startet hier keinen Player.".into())) }
}

#[utoipa::path(delete, path = "/api/v1/admin/party/requests/{id}",
    params(("id" = i32, Path, description = "request id")),
    responses((status = 204, description = "Removed from the queue"), (status = 401, description = "Wrong secret"),
              (status = 404, description = "Not in the queue")),
    security(("admin_secret" = [])))]
#[delete("/admin/party/requests/<id>")]
pub async fn remove_request(_admin: Admin, handle: &State<PartyHandle>, db: Db, id: i32, events: &State<Events>) -> Result<Status, PartyError> {
    handle.get()?;
    run_db(&db, move |c| store::remove(c, id)).await?;
    events.party("queue");
    Ok(Status::NoContent)
}

#[utoipa::path(delete, path = "/api/v1/admin/party/requests",
    responses((status = 204, description = "Queue cleared"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = [])))]
#[delete("/admin/party/requests")]
pub async fn clear_requests(_admin: Admin, handle: &State<PartyHandle>, db: Db, events: &State<Events>) -> Result<Status, PartyError> {
    handle.get()?;
    run_db(&db, |c| Ok(store::clear(c)?)).await?;
    events.party("queue");
    Ok(Status::NoContent)
}

// --- Spotify account (save the party as a playlist) -------------------------

#[derive(Serialize, ToSchema, Debug)]
pub struct LoginStart {
    /// open this in a browser and log in with the host's Spotify account
    pub authorize_url: String,
    pub redirect_uri: String,
}

fn spotify(party: &Party) -> Result<&Arc<super::spotify_web::SpotifyWeb>, PartyError> {
    party.spotify.as_ref().ok_or_else(|| PartyError::Invalid("Nur mit Spotify möglich.".into()))
}

/// A login may be finished within this time.
const LOGIN_TTL: Duration = Duration::from_secs(900);

#[utoipa::path(post, path = "/api/v1/admin/party/spotify/login",
    responses((status = OK, description = "Login started (PKCE)", body = LoginStart), (status = 401, description = "Wrong secret"),
              (status = 503, description = "Client id missing")),
    security(("admin_secret" = [])))]
#[post("/admin/party/spotify/login")]
pub async fn spotify_login(_admin: Admin, handle: &State<PartyHandle>, rocket_conf: &rocket::Config) -> Result<Json<LoginStart>, PartyError> {
    let party = handle.get()?.clone();
    let web = spotify(&party)?.clone();
    let redirect = redirect_uri(&party, rocket_conf);
    let state = super::spotify_web::random_token(16);
    let verifier = super::spotify_web::random_token(48);
    let url = web.authorize_url(&redirect, &state, &verifier).await?;
    *party.oauth.lock().unwrap() = Some((state, verifier, Instant::now()));
    Ok(Json(LoginStart { authorize_url: url, redirect_uri: redirect }))
}

/// Takes `code` and `state` of a finished login and stores the refresh token.
async fn finish_login(party: &Party, rocket_conf: &rocket::Config, code: &str, state: &str) -> Result<(), PartyError> {
    let verifier = {
        let mut pending = party.oauth.lock().unwrap();
        match pending.as_ref() {
            Some((s, v, at)) if s == state && at.elapsed() < LOGIN_TTL => {
                let v = v.clone();
                *pending = None;
                v
            }
            _ => return Err(PartyError::Invalid("Die Anmeldung ist abgelaufen oder gehört nicht zu diesem Server. Bitte neu starten.".into())),
        }
    };
    spotify(party)?.exchange_code(code, &verifier, &redirect_uri(party, rocket_conf)).await?;
    info!("party: Spotify account connected");
    Ok(())
}

/// `code` and `state` from the address the browser was sent to after the login.
fn parse_callback(url: &str) -> Option<(String, String)> {
    let query = url.split_once('?').map(|(_, q)| q).unwrap_or(url);
    let query = query.split('#').next().unwrap_or("");
    let mut code = None;
    let mut state = None;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = rocket::http::RawStr::new(v).percent_decode().ok()?.into_owned();
        match k { "code" => code = Some(v), "state" => state = Some(v), _ => {} }
    }
    Some((code?, state?))
}

#[derive(Deserialize, ToSchema, Debug)]
pub struct CallbackBody {
    /// the whole address from the browser after the login (http://127.0.0.1:...?code=...&state=...)
    pub url: String,
}

#[utoipa::path(post, path = "/api/v1/admin/party/spotify/callback", request_body = CallbackBody,
    responses((status = 204, description = "Account connected"), (status = 401, description = "Wrong secret"),
              (status = 422, description = "Not a valid address or the login expired")),
    security(("admin_secret" = [])))]
#[post("/admin/party/spotify/callback", data = "<body>")]
pub async fn spotify_callback_pasted(_admin: Admin, handle: &State<PartyHandle>, rocket_conf: &rocket::Config,
                                     body: Json<CallbackBody>) -> Result<Status, PartyError> {
    let party = handle.get()?.clone();
    let (code, state) = parse_callback(body.url.trim())
        .ok_or_else(|| PartyError::Invalid("In der Adresse fehlen code und state. Kopier die ganze Adresse aus dem Browser.".into()))?;
    finish_login(&party, rocket_conf, &code, &state).await?;
    Ok(Status::NoContent)
}

#[utoipa::path(get, path = "/api/v1/party/spotify/callback",
    params(("code" = Option<String>, Query, description = "from Spotify"), ("state" = Option<String>, Query, description = "from Spotify"),
           ("error" = Option<String>, Query, description = "from Spotify if the login was refused")),
    responses((status = OK, description = "Redirect target of the Spotify login (HTML page)", content_type = "text/html")))]
#[get("/party/spotify/callback?<code>&<state>&<error>")]
pub async fn spotify_callback(handle: &State<PartyHandle>, rocket_conf: &rocket::Config, code: Option<&str>, state: Option<&str>,
                              error: Option<&str>) -> (Status, RawHtml<String>) {
    let page = |status: Status, text: &str| (status, RawHtml(format!(
        "<!doctype html><html lang=\"de\"><meta charset=\"utf-8\"><title>Soundshouter</title>\
         <body style=\"font-family:sans-serif;background:#0d0d14;color:#f4efe6;padding:2rem\"><h1>Soundshouter</h1><p>{}</p></body></html>", text)));
    let Ok(party) = handle.get() else { return page(Status::NotFound, "Der Party-Modus ist aus.") };
    if error.is_some() { return page(Status::Ok, "Die Anmeldung wurde abgebrochen."); }
    let (Some(code), Some(state)) = (code, state) else { return page(Status::BadRequest, "Es fehlen code und state.") };
    match finish_login(party, rocket_conf, code, state).await {
        Ok(()) => page(Status::Ok, "Spotify ist verbunden. Du kannst dieses Fenster schließen."),
        Err(PartyError::Invalid(m)) | Err(PartyError::NotConfigured(m)) => page(Status::BadRequest, &m),
        Err(_) => page(Status::BadGateway, "Spotify hat die Anmeldung nicht bestätigt. Bitte noch einmal versuchen."),
    }
}

#[utoipa::path(delete, path = "/api/v1/admin/party/spotify/account",
    responses((status = 204, description = "Account disconnected (token deleted)"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = [])))]
#[delete("/admin/party/spotify/account")]
pub async fn spotify_logout(_admin: Admin, handle: &State<PartyHandle>) -> Result<Status, PartyError> {
    let party = handle.get()?.clone();
    let p = party.clone();
    rocket::tokio::task::spawn_blocking(move || p.secrets.set(secrets::SPOTIFY_REFRESH_TOKEN, "")).await
        .map_err(|e| PartyError::Internal(e.to_string()))?.map_err(|e| PartyError::Internal(e.to_string()))?;
    if let Some(web) = &party.spotify { web.forget_tokens(); }
    Ok(Status::NoContent)
}

#[derive(Deserialize, ToSchema, Debug)]
pub struct ExportBody {
    /// name of the new playlist
    pub name: String,
}

#[derive(Serialize, ToSchema, Debug)]
pub struct Exported {
    /// the playlist at Spotify
    pub url: Option<String>,
    pub tracks: usize,
}

#[utoipa::path(post, path = "/api/v1/admin/party/export", request_body = ExportBody,
    responses((status = OK, description = "Played songs saved as a private playlist of the connected account", body = Exported),
              (status = 401, description = "Wrong secret"), (status = 422, description = "Nothing played yet / no name"),
              (status = 503, description = "No Spotify account connected")),
    security(("admin_secret" = [])))]
#[post("/admin/party/export", data = "<body>")]
pub async fn export(_admin: Admin, handle: &State<PartyHandle>, db: Db, body: Json<ExportBody>) -> Result<Json<Exported>, PartyError> {
    let party = handle.get()?.clone();
    let web = spotify(&party)?.clone();
    let name = super::clip(&body.name, 100);
    if name.is_empty() { return Err(PartyError::Invalid("Name fehlt.".into())); }
    let played = run_db(&db, |c| Ok(store::history(c, HISTORY_LIMIT)?)).await?;
    let mut uris: Vec<String> = Vec::new();
    for e in played {
        if e.uri.starts_with("spotify:track:") && !uris.contains(&e.uri) { uris.push(e.uri); }
    }
    if uris.is_empty() { return Err(PartyError::Invalid("Es ist noch kein Spotify-Song gelaufen.".into())); }
    let url = web.create_playlist(&name, "Gewünscht und gevotet auf der LAN, gespielt von Soundshouter.", &uris).await?;
    info!("party: saved {} songs as playlist {:?}", uris.len(), name);
    Ok(Json(Exported { url, tracks: uris.len() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::party::demo::Demo;
    use crate::party::secrets::Secrets;
    use crate::test_util::{test_config, TestDb, TEST_ADMIN_SECRET};
    use rocket::http::{ContentType, Header};
    use rocket::local::blocking::Client;
    use serde_json::Value;

    fn client(db: &TestDb, party: bool) -> Client {
        let conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "test/queue");
        let figment = rocket::Config::figment()
            .merge(("databases.soundshouter.url", db.uri.as_str()))
            .merge(("log_level", "off"));
        let party = party.then(|| {
            let mut pc = crate::config::Party::default();
            pc.provider = "demo".into();
            pc.max_open_per_nick = 2;
            pc.request_interval_ms = 0;
            pc.search_interval_ms = 0;
            let mut p = Party::new(pc, Arc::new(Demo::default()), Arc::new(Secrets::new([1; 32], &db.uri)), None);
            p.run_engine = false; // the queue stays as it is
            Arc::new(p)
        });
        Client::tracked(crate::api::build_rocket_party(figment, conf, Arc::new(crate::control::Control::default()), party)).unwrap()
    }

    fn nick(n: &str) -> Header<'static> { Header::new("X-Nick", n.to_string()) }
    fn admin() -> Header<'static> { Header::new(crate::uploads::ADMIN_HEADER, TEST_ADMIN_SECRET) }

    fn wish(c: &Client, uri: &str, n: &str) -> (Status, Value) {
        let r = c.post("/api/v1/party/requests").header(ContentType::JSON).header(nick(n))
            .body(serde_json::json!({ "uri": uri }).to_string()).dispatch();
        (r.status(), r.into_json().unwrap_or(Value::Null))
    }

    fn state(c: &Client, me: &str) -> Value {
        c.get(format!("/api/v1/party?me={}", me)).dispatch().into_json().unwrap()
    }

    #[test]
    fn party_mode_off() {
        let db = TestDb::new();
        let c = client(&db, false);
        assert_eq!(state(&c, "x")["enabled"], false);
        assert_eq!(c.get("/api/v1/party/search?q=a").dispatch().status(), Status::NotFound);
        assert_eq!(wish(&c, "demo:track:01", "Anna").0, Status::NotFound);
        assert_eq!(c.get("/api/v1/admin/party").header(admin()).dispatch().status(), Status::NotFound);
    }

    #[test]
    fn guests_search_request_and_vote() {
        let db = TestDb::new();
        let c = client(&db, true);
        let s = state(&c, "Anna");
        assert_eq!((s["enabled"].as_bool(), s["provider"].as_str(), s["max_open_per_nick"].as_u64()), (Some(true), Some("demo"), Some(2)));

        let page: Value = c.get("/api/v1/party/search?q=router").dispatch().into_json().unwrap();
        assert_eq!(page["items"].as_array().unwrap().len(), 3);
        assert_eq!(page["artists"][0]["name"], "Die Router");
        let artist: Value = c.get(format!("/api/v1/party/artist?uri={}", page["artists"][0]["uri"].as_str().unwrap())).dispatch().into_json().unwrap();
        assert_eq!(artist["tracks"].as_array().unwrap().len(), 3);
        let album: Value = c.get(format!("/api/v1/party/album?uri={}", page["albums"][0]["uri"].as_str().unwrap())).dispatch().into_json().unwrap();
        assert_eq!(album["album"]["name"], "Die Router Live");
        assert_eq!(c.get("/api/v1/party/album?uri=demo:album:nix").dispatch().status(), Status::NotFound);
        assert_eq!(c.get("/api/v1/party/search?q=%20").dispatch().status(), Status::UnprocessableEntity);

        // nickname required, only songs of this provider
        let r = c.post("/api/v1/party/requests").header(ContentType::JSON).body(r#"{"uri":"demo:track:01"}"#).dispatch();
        assert_eq!(r.status(), Status::BadRequest);
        assert_eq!(wish(&c, "spotify:track:abc", "Anna").0, Status::UnprocessableEntity);
        assert_eq!(wish(&c, "demo:track:99", "Anna").0, Status::NotFound);

        let (st, a) = wish(&c, "demo:track:01", "Anna");
        assert_eq!((st, a["duplicate"].as_bool()), (Status::Ok, Some(false)));
        let (_, b) = wish(&c, "demo:track:02", "Ben");
        assert_eq!(wish(&c, "demo:track:01", "Ben").1["duplicate"], true, "again = vote");
        wish(&c, "demo:track:03", "Anna");
        let (st, err) = wish(&c, "demo:track:04", "anna");
        assert_eq!((st, err["error"].as_str()), (Status::Conflict, Some("too_many_open")));
        assert!(err["message"].as_str().unwrap().contains("2 offene"));

        let s = state(&c, "Ben");
        let titles: Vec<&str> = s["queue"].as_array().unwrap().iter().map(|e| e["title"].as_str().unwrap()).collect();
        assert_eq!(titles, ["Ping 1337", "Kabelsalat", "Lagspike"]);
        assert_eq!(s["queue"][0]["votes"], 2);
        assert_eq!(s["queue"][0]["voted"], true);
        assert_eq!(s["queue"][0]["requested_by"], "Anna");
        assert_eq!(state(&c, "Anna")["my_open"], 2);

        let id = b["id"].as_i64().unwrap();
        let vote = |n: &str| c.post(format!("/api/v1/party/requests/{}/vote", id)).header(nick(n)).dispatch().status();
        assert_eq!(vote("Cem"), Status::NoContent);
        assert_eq!(vote("Dora"), Status::NoContent);
        assert_eq!(state(&c, "")["queue"][0]["title"], "Kabelsalat");
        assert_eq!(c.delete(format!("/api/v1/party/requests/{}/vote", id)).header(nick("Dora")).dispatch().status(), Status::NoContent);
        assert_eq!(c.post("/api/v1/party/requests/9999/vote").header(nick("Dora")).dispatch().status(), Status::NotFound);
        assert_eq!(c.post(format!("/api/v1/party/requests/{}/vote", id)).dispatch().status(), Status::BadRequest);

        // admin: remove one, then clear
        let aid = a["id"].as_i64().unwrap();
        assert_eq!(c.delete(format!("/api/v1/admin/party/requests/{}", aid)).dispatch().status(), Status::Unauthorized);
        assert_eq!(c.delete(format!("/api/v1/admin/party/requests/{}", aid)).header(admin()).dispatch().status(), Status::NoContent);
        assert_eq!(state(&c, "")["queue"].as_array().unwrap().len(), 2);
        assert_eq!(c.delete("/api/v1/admin/party/requests").header(admin()).dispatch().status(), Status::NoContent);
        assert!(state(&c, "")["queue"].as_array().unwrap().is_empty());
        assert_eq!(c.post("/api/v1/admin/party/skip").header(admin()).dispatch().status(), Status::NoContent);

        // mixer with party mode: music level (unknown until the player reports it) and ducking
        let m: Value = c.put("/api/v1/admin/mixer").header(admin()).header(ContentType::JSON)
            .body(r#"{"music": 55, "duck": 20}"#).dispatch().into_json().unwrap();
        assert_eq!((m["music"].as_u64(), m["duck"].as_u64()), (Some(55), Some(20)));
        let a: Value = c.get("/api/v1/admin/party").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(a["duck_percent"], 20);

        // downvotes: threshold from the admin, a queued song is voted out
        assert_eq!(c.put("/api/v1/admin/party/settings").header(admin()).header(ContentType::JSON)
            .body(r#"{"downvote_threshold": 2}"#).dispatch().status(), Status::NoContent);
        assert_eq!(state(&c, "")["downvote_threshold"], 2);
        assert_eq!(c.put("/api/v1/admin/party/settings").header(admin()).header(ContentType::JSON)
            .body(r#"{"autoplay": false}"#).dispatch().status(), Status::NoContent);
        let a: Value = c.get("/api/v1/admin/party").header(admin()).dispatch().into_json().unwrap();
        assert_eq!((a["autoplay"].as_bool(), a["downvote_threshold"].as_u64()), (Some(false), Some(2)));
        let (_, w) = wish(&c, "demo:track:07", "Finn");
        let wid = w["id"].as_i64().unwrap();
        let down = |n: &str| c.post(format!("/api/v1/party/requests/{}/downvote", wid)).header(nick(n)).dispatch();
        assert_eq!(down("Gina").into_json::<Value>().unwrap(), serde_json::json!({"downvotes": 1, "removed": false}));
        assert_eq!(down("Hans").into_json::<Value>().unwrap()["removed"], true);
        assert_eq!(down("Ida").status(), Status::NotFound);
        assert!(state(&c, "")["queue"].as_array().unwrap().iter().all(|e| e["id"] != wid));
        assert_eq!(c.put("/api/v1/admin/party/settings").header(admin()).header(ContentType::JSON)
            .body(r#"{"downvote_threshold": 500}"#).dispatch().status(), Status::UnprocessableEntity);

        // fallback playlist: list, choose, clear
        let lists: Value = c.get("/api/v1/admin/party/playlists?q=keller").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(lists[0]["uri"], "demo:playlist:chill");
        let put_fb = |p: &str| c.put("/api/v1/admin/party/fallback").header(admin()).header(ContentType::JSON)
            .body(serde_json::json!({ "playlist": p }).to_string()).dispatch();
        let r = put_fb("demo:playlist:chill");
        assert_eq!(r.status(), Status::Ok);
        assert_eq!(r.into_json::<Value>().unwrap()["name"], "Chillout im Keller");
        let a: Value = c.get("/api/v1/admin/party").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(a["fallback_playlist"]["uri"], "demo:playlist:chill");
        assert_eq!(put_fb("https://example.com").status(), Status::UnprocessableEntity);
        // only added, not played
        let r = c.put("/api/v1/admin/party/fallback").header(admin()).header(ContentType::JSON)
            .body(r#"{"playlist": "demo:playlist:fuellmusik", "activate": false}"#).dispatch();
        assert_eq!(r.status(), Status::Ok);
        let a: Value = c.get("/api/v1/admin/party").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(a["fallback_playlist"]["uri"], "demo:playlist:chill");
        assert_eq!(a["saved_playlists"].as_array().unwrap().len(), 2);
        assert_eq!(c.delete("/api/v1/admin/party/playlists/saved?uri=demo:playlist:fuellmusik").header(admin()).dispatch().status(), Status::NoContent);
        // both are remembered; one is active; forgetting the active one stops the fallback
        put_fb("demo:playlist:party");
        let a: Value = c.get("/api/v1/admin/party").header(admin()).dispatch().into_json().unwrap();
        let uris: Vec<&str> = a["saved_playlists"].as_array().unwrap().iter().map(|p| p["uri"].as_str().unwrap()).collect();
        assert_eq!((uris, a["fallback_playlist"]["uri"].as_str()), (vec!["demo:playlist:chill", "demo:playlist:party"], Some("demo:playlist:party")));
        assert_eq!(put_fb("demo:playlist:chill").into_json::<Value>().unwrap()["name"], "Chillout im Keller", "taken from the list");
        assert_eq!(c.delete("/api/v1/admin/party/playlists/saved?uri=demo:playlist:chill").header(admin()).dispatch().status(), Status::NoContent);
        let a: Value = c.get("/api/v1/admin/party").header(admin()).dispatch().into_json().unwrap();
        assert_eq!((a["fallback_playlist"].clone(), a["saved_playlists"].as_array().unwrap().len()), (Value::Null, 1));
        assert_eq!(c.delete("/api/v1/admin/party/playlists/saved?uri=demo:playlist:x").header(admin()).dispatch().status(), Status::NotFound);
        assert_eq!(put_fb("").into_json::<Value>().unwrap(), Value::Null);

        // stop and start the music
        assert_eq!(c.post("/api/v1/admin/party/stop").dispatch().status(), Status::Unauthorized);
        assert_eq!(c.post("/api/v1/admin/party/stop").header(admin()).dispatch().status(), Status::NoContent);
        assert_eq!(state(&c, "")["stopped"], true);
        assert_eq!(wish(&c, "demo:track:05", "Emil").0, Status::Ok, "requests still queue up");
        assert_eq!(c.post("/api/v1/admin/party/play").header(admin()).dispatch().status(), Status::NoContent);
        assert_eq!(state(&c, "")["stopped"], false);
        assert_eq!(c.post("/api/v1/admin/party/player/restart").header(admin()).dispatch().status(), Status::UnprocessableEntity,
                   "the demo has no player process");
        assert_eq!(c.get("/api/v1/party/history").dispatch().into_json::<Value>().unwrap(), serde_json::json!([]));
    }

    /// With the engine running (as in `serve`): a request starts playing by itself.
    #[test]
    fn the_engine_plays_a_request() {
        let db = TestDb::new();
        let conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "test/queue");
        let figment = rocket::Config::figment().merge(("databases.soundshouter.url", db.uri.as_str())).merge(("log_level", "off"));
        let pc = crate::config::Party { request_interval_ms: 0, ..Default::default() };
        let party = Arc::new(Party::new(pc, Arc::new(Demo::default()), Arc::new(Secrets::new([1; 32], &db.uri)), None));
        let c = Client::tracked(crate::api::build_rocket_party(figment, conf, Arc::new(crate::control::Control::default()), Some(party))).unwrap();
        let (_, r) = wish(&c, "demo:track:04", "Anna");
        for _ in 0..40 {
            let s = state(&c, "Anna");
            // queue and song are read one after the other: wait until both show it
            if s["now"]["request_id"] == r["id"] && s["queue"].as_array().unwrap().is_empty() {
                assert_eq!(s["now"]["playing"], true);
                assert_eq!(s["now"]["track"]["title"], "Magenta Nacht");
                assert_eq!(s["playing"]["requested_by"], "Anna");
                assert!(s["queue"].as_array().unwrap().is_empty());
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("request was not played");
    }

    #[test]
    fn requests_are_rate_limited() {
        let db = TestDb::new();
        let conf = test_config(&db.uri, db.dir.path().join("sounds"), 1, "test/queue");
        let figment = rocket::Config::figment().merge(("databases.soundshouter.url", db.uri.as_str())).merge(("log_level", "off"));
        let pc = crate::config::Party { request_interval_ms: 60_000, ..Default::default() };
        let party = Arc::new(Party::new(pc, Arc::new(Demo::default()), Arc::new(Secrets::new([1; 32], &db.uri)), None));
        let c = Client::tracked(crate::api::build_rocket_party(figment, conf, Arc::new(crate::control::Control::default()), Some(party))).unwrap();
        assert_eq!(wish(&c, "demo:track:01", "Anna").0, Status::Ok);
        assert_eq!(wish(&c, "demo:track:02", "Anna").0, Status::TooManyRequests);
    }

    #[test]
    fn admin_credentials_are_stored_but_never_shown() {
        let db = TestDb::new();
        let c = client(&db, true);
        assert_eq!(c.get("/api/v1/admin/party").dispatch().status(), Status::Unauthorized);
        let s: Value = c.get("/api/v1/admin/party").header(admin()).dispatch().into_json().unwrap();
        assert_eq!(s["provider"], "demo");
        assert_eq!(s["credentials"], serde_json::json!([]));
        assert_eq!(s["can_export"], false);
        // the demo provider has no credentials
        let r = c.put("/api/v1/admin/party/credentials").header(admin()).header(ContentType::JSON)
            .body(r#"{"spotify_client_secret":"x"}"#).dispatch();
        assert_eq!(r.status(), Status::UnprocessableEntity);
        assert_eq!(c.post("/api/v1/admin/party/spotify/login").header(admin()).dispatch().status(), Status::UnprocessableEntity);
        assert_eq!(c.get("/api/v1/party/spotify/callback?code=a&state=b").dispatch().status(), Status::BadRequest,
                   "no login running");
    }

    #[test]
    fn callback_addresses_are_parsed() {
        assert_eq!(parse_callback("http://127.0.0.1:8000/cb?code=AQ%2Bx&state=abc"), Some(("AQ+x".into(), "abc".into())));
        assert_eq!(parse_callback("code=1&state=2#frag"), Some(("1".into(), "2".into())));
        assert_eq!(parse_callback("http://127.0.0.1/cb?error=access_denied&state=x"), None);
    }
}
