//! Nicknames and the leaderboard.
//!
//! There are no accounts: the web app sends the nickname it uses in the `X-Nick`
//! header (percent-encoded). Every SHOUT (`POST /play/<id>`) with a nickname counts
//! one shout; the games in the web app report the points of a finished run with
//! `POST /leaderboard/<game>`. Highscore = jumprun_best + keller_best +
//! shout_weight × shouts (`[leaderboard]` in config.toml).
//!
//! Abuse protection without accounts: valid nicknames only, game points must be
//! plausible for the reported playing time (`max_points_per_second`), and per client
//! IP at most one counted shout per second and one game result every few seconds.
//! Admins can delete single entries or reset the board.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use diesel::prelude::*;
use log::error;
use rocket::http::{RawStr, Status};
use rocket::request::{FromRequest, Outcome, Request};
use rocket::serde::json::Json;
use rocket::serde::{Deserialize, Serialize};
use rocket::{delete, get, post, State};
use utoipa::ToSchema;

use crate::config::Config;
use crate::db::models::Player;
use crate::db::Db;
use crate::uploads::Admin;

/// Header with the (percent-encoded) nickname.
pub const NICK_HEADER: &str = "X-Nick";
pub const MAX_NICK: usize = 20;
/// Games that report points.
pub const GAMES: [&str; 2] = ["jumprun", "keller"];
/// Longest accepted run (6 h).
const MAX_SECONDS: u32 = 6 * 3600;
/// Per IP: at most one counted shout within this time (the shout itself always plays).
const SHOUT_INTERVAL: Duration = Duration::from_secs(1);
/// Per IP: at most one game result within this time.
const GAME_INTERVAL: Duration = Duration::from_secs(3);
const MAX_LIMITER_ENTRIES: usize = 4096;
/// Longest interval a limit may have; older entries are dropped when the table is full.
const LIMITER_MEMORY: Duration = Duration::from_secs(3600);

// ---------------------------------------------------------------------------
// nickname

/// Trimmed nickname with letters, digits, space, `.`, `_` and `-`, 1–20 characters.
pub fn clean_nick(raw: &str) -> Option<String> {
    let n = raw.trim();
    let len = n.chars().count();
    if len == 0 || len > MAX_NICK {
        return None;
    }
    if !n.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-')) {
        return None;
    }
    Some(n.to_string())
}

/// Request guard: the nickname from `X-Nick`, `None` if missing or invalid.
#[derive(Clone)]
pub struct Nick(pub Option<String>);

#[rocket::async_trait]
impl<'r> FromRequest<'r> for Nick {
    type Error = ();

    async fn from_request(req: &'r Request<'_>) -> Outcome<Self, ()> {
        let nick = req.headers().get_one(NICK_HEADER)
            .and_then(|v| RawStr::new(v).percent_decode().ok().map(|s| s.into_owned()))
            .and_then(|v| clean_nick(&v));
        Outcome::Success(Nick(nick))
    }
}

// ---------------------------------------------------------------------------
// rate limits per client IP

#[derive(Default)]
pub struct Limiter {
    last: Mutex<HashMap<(IpAddr, &'static str), Instant>>,
}

impl Limiter {
    /// true if `what` from `ip` is allowed now (and remembers it)
    pub fn allow(&self, ip: Option<IpAddr>, what: &'static str, interval: Duration, now: Instant) -> bool {
        if interval.is_zero() {
            return true;
        }
        let ip = ip.unwrap_or(IpAddr::from([0, 0, 0, 0]));
        let mut last = self.last.lock().unwrap();
        if last.len() > MAX_LIMITER_ENTRIES {
            last.retain(|_, t| now.saturating_duration_since(*t) < LIMITER_MEMORY);
        }
        match last.get(&(ip, what)) {
            Some(t) if now.saturating_duration_since(*t) < interval => false,
            _ => {
                last.insert((ip, what), now);
                true
            }
        }
    }
}

// ---------------------------------------------------------------------------
// database

/// Counts one shout for `nick` (creates the entry if needed).
pub fn record_shout(c: &mut SqliteConnection, nick: &str) -> QueryResult<usize> {
    diesel::sql_query("INSERT INTO player (nick, shouts) VALUES (?, 1) \
                       ON CONFLICT(nick) DO UPDATE SET shouts = shouts + 1, updated_at = CURRENT_TIMESTAMP")
        .bind::<diesel::sql_types::Text, _>(nick)
        .execute(c)
}

/// Records a finished run: best = max(best, points), total += points.
pub fn record_game(c: &mut SqliteConnection, game: &str, nick: &str, points: i32) -> QueryResult<usize> {
    let sql = match game {
        "jumprun" => "INSERT INTO player (nick, jumprun_best, jumprun_total) VALUES (?1, ?2, ?2) \
                      ON CONFLICT(nick) DO UPDATE SET jumprun_best = max(jumprun_best, ?2), \
                      jumprun_total = jumprun_total + ?2, updated_at = CURRENT_TIMESTAMP",
        "keller" => "INSERT INTO player (nick, keller_best, keller_total) VALUES (?1, ?2, ?2) \
                     ON CONFLICT(nick) DO UPDATE SET keller_best = max(keller_best, ?2), \
                     keller_total = keller_total + ?2, updated_at = CURRENT_TIMESTAMP",
        _ => return Err(diesel::result::Error::NotFound),
    };
    diesel::sql_query(sql)
        .bind::<diesel::sql_types::Text, _>(nick)
        .bind::<diesel::sql_types::Integer, _>(points)
        .execute(c)
}

fn load_players(c: &mut SqliteConnection) -> QueryResult<Vec<Player>> {
    use crate::db::schema::player::dsl::*;
    player.select(Player::as_select()).load(c)
}

// ---------------------------------------------------------------------------
// ranking

/// One row of the leaderboard.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct Entry {
    pub rank: u32,
    pub nick: String,
    pub shouts: i32,
    pub jumprun_best: i32,
    pub keller_best: i32,
    pub jumprun_total: i32,
    pub keller_total: i32,
    /// jumprun_best + keller_best + shout_weight × shouts
    pub score: i64,
}

#[derive(Serialize, ToSchema, Debug)]
pub struct Board {
    pub shout_weight: u32,
    pub entries: Vec<Entry>,
    /// the entry of `?me=<nick>`, also when it is not in `entries`
    pub me: Option<Entry>,
}

pub fn score(p: &Player, shout_weight: u32) -> i64 {
    p.jumprun_best as i64 + p.keller_best as i64 + shout_weight as i64 * p.shouts as i64
}

/// Sorted by score, then shouts, then nickname; equal scores share a rank.
pub fn rank(players: &[Player], shout_weight: u32) -> Vec<Entry> {
    let mut rows: Vec<(i64, &Player)> = players.iter().map(|p| (score(p, shout_weight), p)).collect();
    rows.sort_by(|a, b| b.0.cmp(&a.0)
        .then(b.1.shouts.cmp(&a.1.shouts))
        .then(a.1.nick.to_lowercase().cmp(&b.1.nick.to_lowercase())));
    let mut out: Vec<Entry> = Vec::with_capacity(rows.len());
    for (i, (s, p)) in rows.iter().enumerate() {
        let r = match out.last() { Some(prev) if prev.score == *s => prev.rank, _ => i as u32 + 1 };
        out.push(Entry { rank: r, nick: p.nick.clone(), shouts: p.shouts, jumprun_best: p.jumprun_best,
                         keller_best: p.keller_best, jumprun_total: p.jumprun_total,
                         keller_total: p.keller_total, score: *s });
    }
    out
}

// ---------------------------------------------------------------------------
// errors

#[derive(Debug, PartialEq)]
pub enum BoardError {
    BadNick,
    UnknownGame,
    Implausible(String),
    TooFast,
    NotFound,
    Internal(String),
}

impl<'r> rocket::response::Responder<'r, 'static> for BoardError {
    fn respond_to(self, req: &'r Request<'_>) -> rocket::response::Result<'static> {
        let (status, msg) = match self {
            BoardError::BadNick => (Status::BadRequest,
                "Nickname fehlt oder ist ungültig (1–20 Zeichen: Buchstaben, Zahlen, Leerzeichen, . _ -)".to_string()),
            BoardError::UnknownGame => (Status::NotFound, "unbekanntes Spiel".to_string()),
            BoardError::Implausible(m) => (Status::UnprocessableEntity, m),
            BoardError::TooFast => (Status::TooManyRequests, "zu viele Ergebnisse, bitte kurz warten".to_string()),
            BoardError::NotFound => (Status::NotFound, "kein Eintrag".to_string()),
            BoardError::Internal(m) => {
                error!("leaderboard: {}", m);
                (Status::InternalServerError, "internal error".to_string())
            }
        };
        rocket::response::Response::build_from(Json(serde_json::json!({ "error": msg })).respond_to(req)?)
            .status(status)
            .ok()
    }
}

impl From<diesel::result::Error> for BoardError {
    fn from(e: diesel::result::Error) -> Self { BoardError::Internal(e.to_string()) }
}

// ---------------------------------------------------------------------------
// endpoints

#[utoipa::path(
    get,
    path = "/api/v1/leaderboard",
    params(
        ("limit" = Option<u32>, Query, description = "number of entries, 1–100, default 20"),
        ("me" = Option<String>, Query, description = "nickname whose entry is returned in `me`")
    ),
    responses((status = OK, description = "Leaderboard, best first", body = Board))
)]
#[get("/leaderboard?<limit>&<me>")]
pub async fn leaderboard(db: Db, config: &State<Config>, limit: Option<u32>, me: Option<&str>) -> Result<Json<Board>, BoardError> {
    let weight = config.leaderboard().shout_weight;
    let limit = limit.unwrap_or(20).clamp(1, 100) as usize;
    let me = me.and_then(clean_nick).map(|n| n.to_lowercase());
    let players = db.run(load_players).await?;
    let all = rank(&players, weight);
    let mine = me.and_then(|n| all.iter().find(|e| e.nick.to_lowercase() == n).cloned());
    Ok(Json(Board { shout_weight: weight, entries: all.into_iter().take(limit).collect(), me: mine }))
}

/// Result of a finished run.
#[derive(Deserialize, ToSchema, Debug)]
pub struct GameResult {
    /// points of the run
    pub points: u32,
    /// playing time of the run in seconds
    pub seconds: u32,
    /// nickname; if missing, the `X-Nick` header is used
    pub nick: Option<String>,
}

#[utoipa::path(
    post,
    path = "/api/v1/leaderboard/{game}",
    params(("game" = String, Path, description = "jumprun or keller"),
           ("X-Nick" = Option<String>, Header, description = "percent-encoded nickname")),
    request_body = GameResult,
    responses(
        (status = OK, description = "Recorded; returns the updated entry", body = Entry),
        (status = 400, description = "Nickname missing or invalid"),
        (status = 404, description = "Unknown game"),
        (status = 422, description = "Points not plausible for the playing time"),
        (status = 429, description = "Too many results from this client")
    )
)]
#[post("/leaderboard/<game>", data = "<result>")]
pub async fn post_game(db: Db, config: &State<Config>, limiter: &State<Limiter>, ip: Option<IpAddr>,
                       header_nick: Nick, game: &str, result: Json<GameResult>) -> Result<Json<Entry>, BoardError> {
    let game: &'static str = GAMES.iter().find(|g| **g == game).copied().ok_or(BoardError::UnknownGame)?;
    let nick = match &result.nick {
        Some(n) => clean_nick(n).ok_or(BoardError::BadNick)?,
        None => header_nick.0.ok_or(BoardError::BadNick)?,
    };
    let settings = config.leaderboard();
    check_plausible(result.points, result.seconds, settings.max_points_per_second)?;
    if !limiter.allow(ip, "game", GAME_INTERVAL, Instant::now()) {
        return Err(BoardError::TooFast);
    }
    let points = result.points as i32;
    let key = nick.to_lowercase();
    let players = db.run(move |c| {
        record_game(c, game, &nick, points)?;
        load_players(c)
    }).await?;
    rank(&players, settings.shout_weight).into_iter()
        .find(|e| e.nick.to_lowercase() == key)
        .map(Json)
        .ok_or(BoardError::NotFound)
}

/// Extra points a short run may have on top of the rate (a PROST or a speaker block
/// right at the start), so short honest runs are not rejected.
pub const BURST_POINTS: u64 = 300;

/// Points must fit the playing time: at most `max_per_second` per second plus a burst.
pub fn check_plausible(points: u32, seconds: u32, max_per_second: u32) -> Result<(), BoardError> {
    if seconds == 0 || seconds > MAX_SECONDS {
        return Err(BoardError::Implausible(format!("Spielzeit muss zwischen 1 und {} s liegen", MAX_SECONDS)));
    }
    if points as u64 > seconds as u64 * max_per_second as u64 + BURST_POINTS {
        return Err(BoardError::Implausible(format!("{} Punkte in {} s sind nicht plausibel", points, seconds)));
    }
    Ok(())
}

/// Counts a shout for the nickname (called by `POST /play/<id>` after queueing).
pub async fn count_shout(db: &Db, limiter: &Limiter, ip: Option<IpAddr>, nick: Nick) {
    let Some(nick) = nick.0 else { return };
    if !limiter.allow(ip, "shout", SHOUT_INTERVAL, Instant::now()) {
        return;
    }
    if let Err(e) = db.run(move |c| record_shout(c, &nick)).await {
        error!("could not count shout: {}", e);
    }
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/leaderboard/{nick}",
    params(("nick" = String, Path, description = "nickname")),
    responses((status = 204, description = "Entry deleted"), (status = 404, description = "No such entry"),
              (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[delete("/admin/leaderboard/<nick>")]
pub async fn delete_entry(_admin: Admin, db: Db, nick: &str) -> Result<Status, BoardError> {
    let n = nick.to_string();
    let deleted = db.run(move |c| {
        diesel::sql_query("DELETE FROM player WHERE nick = ?")
            .bind::<diesel::sql_types::Text, _>(n)
            .execute(c)
    }).await?;
    if deleted == 0 { Err(BoardError::NotFound) } else { Ok(Status::NoContent) }
}

#[utoipa::path(
    delete,
    path = "/api/v1/admin/leaderboard",
    responses((status = 204, description = "Leaderboard reset"), (status = 401, description = "Wrong secret")),
    security(("admin_secret" = []))
)]
#[delete("/admin/leaderboard")]
pub async fn reset(_admin: Admin, db: Db) -> Result<Status, BoardError> {
    db.run(|c| diesel::delete(crate::db::schema::player::table).execute(c)).await?;
    Ok(Status::NoContent)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TestDb;

    fn player(nick: &str, shouts: i32, jr: i32, k: i32) -> Player {
        Player { id: 0, nick: nick.into(), shouts, jumprun_best: jr, jumprun_total: jr, keller_best: k,
                 keller_total: k, updated_at: String::new() }
    }

    #[test]
    fn nicknames_are_validated() {
        assert_eq!(clean_nick("  Jo  ").as_deref(), Some("Jo"));
        assert_eq!(clean_nick("Gast-123").as_deref(), Some("Gast-123"));
        assert_eq!(clean_nick("Jörg der_2.").as_deref(), Some("Jörg der_2."));
        assert_eq!(clean_nick(""), None);
        assert_eq!(clean_nick("   "), None);
        assert_eq!(clean_nick("<script>"), None);
        assert_eq!(clean_nick(&"x".repeat(21)), None);
        assert_eq!(clean_nick(&"ä".repeat(20)).map(|n| n.chars().count()), Some(20));
    }

    #[test]
    fn ranking_uses_the_formula_and_shares_ranks() {
        let ps = vec![player("a", 1, 100, 0), player("b", 20, 0, 0), player("c", 0, 50, 150), player("d", 5, 50, 0)];
        let r = rank(&ps, 10);
        assert_eq!(r.iter().map(|e| (e.nick.as_str(), e.score, e.rank)).collect::<Vec<_>>(),
                   vec![("b", 200, 1), ("c", 200, 1), ("a", 110, 3), ("d", 100, 4)]);
        let r = rank(&ps, 1);
        assert_eq!(r[0].nick, "c");
    }

    #[test]
    fn game_points_must_be_plausible() {
        assert!(check_plausible(400 + 300, 10, 40).is_ok());
        assert!(matches!(check_plausible(401 + 300, 10, 40), Err(BoardError::Implausible(_))));
        assert!(check_plausible(250, 2, 40).is_ok(), "short run with a burst");
        assert!(matches!(check_plausible(0, 0, 40), Err(BoardError::Implausible(_))));
        assert!(matches!(check_plausible(1, 7 * 3600, 40), Err(BoardError::Implausible(_))));
    }

    #[test]
    fn limiter_per_ip_and_kind() {
        let l = Limiter::default();
        let a: Option<IpAddr> = Some("10.0.0.1".parse().unwrap());
        let b: Option<IpAddr> = Some("10.0.0.2".parse().unwrap());
        let t = Instant::now();
        assert!(l.allow(a, "game", GAME_INTERVAL, t));
        assert!(!l.allow(a, "game", GAME_INTERVAL, t + Duration::from_secs(1)));
        assert!(l.allow(b, "game", GAME_INTERVAL, t + Duration::from_secs(1)), "other IP");
        assert!(l.allow(a, "shout", SHOUT_INTERVAL, t + Duration::from_secs(1)), "other kind");
        assert!(l.allow(a, "game", GAME_INTERVAL, t + Duration::from_secs(3)));
    }

    #[test]
    fn shouts_and_games_are_stored_per_nick_case_insensitive() {
        let db = TestDb::new();
        let c = &mut db.conn();
        record_shout(c, "Jo").unwrap();
        record_shout(c, "jo").unwrap();
        record_game(c, "jumprun", "JO", 120).unwrap();
        record_game(c, "jumprun", "Jo", 80).unwrap();
        record_game(c, "keller", "Jo", 30).unwrap();
        record_shout(c, "Kim").unwrap();
        assert!(record_game(c, "pong", "Jo", 1).is_err());
        let ps = load_players(c).unwrap();
        assert_eq!(ps.len(), 2);
        let jo = ps.iter().find(|p| p.nick == "Jo").unwrap();
        assert_eq!((jo.shouts, jo.jumprun_best, jo.jumprun_total, jo.keller_best, jo.keller_total), (2, 120, 200, 30, 30));
    }
}
