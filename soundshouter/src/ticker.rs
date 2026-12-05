//! The fixed texts of the ticker in the web app ("LAUTSPRECHER AN, RECHNER AN", ...).
//! Admins can change them; they are kept in `ticker.json` next to the database and go
//! to all browsers at once (SSE event `ticker`). Without a file the defaults apply.

use std::path::PathBuf;
use std::sync::Mutex;

use log::{info, warn};
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::serde::{Deserialize, Serialize};
use rocket::{get, put, State};
use utoipa::ToSchema;

use crate::config::Config;
use crate::events::Events;
use crate::uploads::Admin;

pub const DEFAULT_LINES: [&str; 3] = ["LAUTSPRECHER AN, RECHNER AN", "SHOUT VERANTWORTUNGSVOLL", "ping lan.party: ttl=1337"];
pub const MAX_LINES: usize = 10;
pub const MAX_LEN: usize = 80;

/// The ticker texts (managed by Rocket).
pub struct Ticker {
    lines: Mutex<Vec<String>>,
    path: Option<PathBuf>,
}

#[derive(Serialize, Deserialize, ToSchema, Debug, Clone, PartialEq)]
pub struct TickerLines {
    /// the texts, in order; an empty list restores the defaults
    pub lines: Vec<String>,
}

fn defaults() -> Vec<String> { DEFAULT_LINES.iter().map(|s| s.to_string()).collect() }

impl Ticker {
    /// Loads `ticker.json` next to the database.
    pub fn for_config(conf: &Config) -> Self {
        let path = std::path::Path::new(&conf.general.db_uri).parent().map(|d| d.join("ticker.json"));
        let lines = path.as_ref().and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| match serde_json::from_str::<TickerLines>(&t) {
                Ok(l) => Some(l.lines),
                Err(e) => { warn!("ticker.json: {}", e); None }
            })
            .filter(|l| !l.is_empty())
            .unwrap_or_else(defaults);
        Ticker { lines: Mutex::new(lines), path }
    }

    pub fn lines(&self) -> Vec<String> { self.lines.lock().unwrap().clone() }

    /// Cleans and stores the texts; an empty list means the defaults.
    pub fn set(&self, raw: &[String]) -> Result<Vec<String>, String> {
        let lines: Vec<String> = raw.iter()
            .map(|l| l.chars().filter(|c| !c.is_control()).collect::<String>().trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if lines.len() > MAX_LINES { return Err(format!("Höchstens {} Texte.", MAX_LINES)); }
        if lines.iter().any(|l| l.chars().count() > MAX_LEN) { return Err(format!("Höchstens {} Zeichen pro Text.", MAX_LEN)); }
        let lines = if lines.is_empty() { defaults() } else { lines };
        *self.lines.lock().unwrap() = lines.clone();
        if let Some(p) = &self.path {
            let text = serde_json::to_string_pretty(&TickerLines { lines: lines.clone() }).unwrap_or_default();
            if let Err(e) = std::fs::write(p, text) { warn!("{}: {}", p.display(), e); }
        }
        Ok(lines)
    }
}

#[utoipa::path(get, path = "/api/v1/ticker",
    responses((status = OK, description = "The fixed texts of the ticker", body = TickerLines)))]
#[get("/ticker")]
pub fn ticker(t: &State<Ticker>) -> Json<TickerLines> {
    Json(TickerLines { lines: t.lines() })
}

#[utoipa::path(put, path = "/api/v1/admin/ticker", request_body = TickerLines,
    responses((status = OK, description = "Stored and sent to all browsers; an empty list restores the defaults", body = TickerLines),
              (status = 401, description = "Wrong secret"), (status = 422, description = "Too many or too long texts")),
    security(("admin_secret" = [])))]
#[put("/admin/ticker", data = "<body>")]
pub fn set_ticker(_admin: Admin, t: &State<Ticker>, events: &State<Events>, body: Json<TickerLines>)
    -> Result<Json<TickerLines>, (Status, Json<serde_json::Value>)> {
    let lines = t.set(&body.lines).map_err(|m| (Status::UnprocessableEntity, Json(serde_json::json!({ "error": "invalid", "message": m }))))?;
    info!("ticker texts changed by an admin");
    events.ticker(lines.clone());
    Ok(Json(TickerLines { lines }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_cleaned_limited_and_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ticker.json");
        let t = Ticker { lines: Mutex::new(defaults()), path: Some(path.clone()) };
        assert_eq!(t.set(&["  Hallo LAN \u{7}".into(), "".into(), "Bier kalt".into()]).unwrap(), ["Hallo LAN", "Bier kalt"]);
        assert!(path.exists());
        assert!(t.set(&vec!["x".to_string(); 11]).is_err());
        assert!(t.set(&["y".repeat(81)]).is_err());
        assert_eq!(t.lines(), ["Hallo LAN", "Bier kalt"], "a refused change keeps the texts");
        assert_eq!(t.set(&[]).unwrap(), defaults(), "empty = defaults");
    }
}
