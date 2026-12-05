//! Spotify Web API: search (client credentials, no user), and the host's account
//! (authorization code with PKCE) to save the party as a playlist.
//!
//! State of the API as of December 2026 (changes of February 2026): search returns at
//! most 10 results per request (`limit` 0–10, `offset` up to 1000); `GET /tracks/{id}`
//! still exists (the batch endpoint was removed); playlists are created with
//! `POST /me/playlists` and filled with `POST /playlists/{id}/items` (max. 100 URIs per
//! request). Every installation uses its own developer app (Development Mode: Premium
//! of the app owner, at most 5 users), so client id and secret are entered by the host.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::secrets::{self, Secrets};
use super::{ProviderError, SearchPage, Track};
use std::sync::Arc;

pub const ACCOUNTS: &str = "https://accounts.spotify.com";
pub const API: &str = "https://api.spotify.com/v1";
const SCOPES: &str = "playlist-modify-private playlist-modify-public playlist-read-private playlist-read-collaborative";
const PAGE: u32 = 10;

pub struct SpotifyWeb {
    secrets: Arc<Secrets>,
    http: reqwest::Client,
    accounts: String,
    api: String,
    /// open.spotify.com (oEmbed: names of playlists the Web API does not show)
    web: String,
    /// client credentials token and when it expires
    app_token: Mutex<Option<(String, Instant)>>,
    user_token: Mutex<Option<(String, Instant)>>,
}

/// Random URL-safe text (`bytes` random bytes).
pub fn random_token(bytes: usize) -> String {
    let raw: Vec<u8> = (0..bytes).map(|_| rand::random::<u8>()).collect();
    URL_SAFE_NO_PAD.encode(raw)
}

/// PKCE: base64url(SHA-256(verifier)) without padding.
pub fn code_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn unavailable(e: reqwest::Error) -> ProviderError {
    ProviderError::Unavailable(format!("Spotify Web API: {}", e))
}

/// URL-encodes a query value.
fn enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

impl SpotifyWeb {
    pub fn new(secrets: Arc<Secrets>) -> Self {
        let mut w = Self::with_urls(secrets, ACCOUNTS, API);
        w.web = "https://open.spotify.com".into();
        w
    }

    /// With other base URLs (tests use a mock server).
    pub fn with_urls(secrets: Arc<Secrets>, accounts: &str, api: &str) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(10))
            .build().expect("http client");
        SpotifyWeb { secrets, http, accounts: accounts.trim_end_matches('/').into(), api: api.trim_end_matches('/').into(),
                     web: accounts.trim_end_matches('/').into(),
                     app_token: Mutex::new(None), user_token: Mutex::new(None) }
    }

    pub fn forget_tokens(&self) {
        *self.app_token.lock().unwrap() = None;
        *self.user_token.lock().unwrap() = None;
    }

    async fn secret(&self, name: &'static str) -> Option<String> {
        let s = self.secrets.clone();
        rocket::tokio::task::spawn_blocking(move || s.get(name)).await.ok().flatten()
    }

    async fn client(&self) -> Result<(String, String), ProviderError> {
        match (self.secret(secrets::SPOTIFY_CLIENT_ID).await, self.secret(secrets::SPOTIFY_CLIENT_SECRET).await) {
            (Some(id), Some(secret)) => Ok((id, secret)),
            _ => Err(ProviderError::NotConfigured("Für die Suche fehlen Client-ID und Client-Secret der Spotify-App (Admin > Party).".into())),
        }
    }

    pub async fn has_credentials(&self) -> bool { self.client().await.is_ok() }

    async fn token_request(&self, form: &[(&str, &str)], basic: Option<(&str, &str)>) -> Result<Value, ProviderError> {
        let mut req = self.http.post(format!("{}/api/token", self.accounts)).form(form);
        if let Some((id, secret)) = basic {
            req = req.header("Authorization", format!("Basic {}", STANDARD.encode(format!("{}:{}", id, secret))));
        }
        let res = req.send().await.map_err(unavailable)?;
        let status = res.status();
        let body: Value = res.json().await.unwrap_or(Value::Null);
        if status.is_success() { return Ok(body); }
        let reason = body["error_description"].as_str().or(body["error"].as_str()).unwrap_or("").to_string();
        if status.as_u16() == 400 || status.as_u16() == 401 {
            Err(ProviderError::NotConfigured(format!("Spotify lehnt die Zugangsdaten ab ({}).", reason)))
        } else {
            Err(ProviderError::Failed(format!("Spotify token: HTTP {} {}", status, reason)))
        }
    }

    fn take_token(body: &Value) -> Result<(String, Instant), ProviderError> {
        let token = body["access_token"].as_str().ok_or_else(|| ProviderError::Failed("Spotify: kein access_token".into()))?;
        let secs = body["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
        Ok((token.to_string(), Instant::now() + Duration::from_secs(secs)))
    }

    /// Client credentials token (cached until shortly before it expires).
    async fn app_token(&self) -> Result<String, ProviderError> {
        if let Some((t, until)) = self.app_token.lock().unwrap().as_ref() {
            if Instant::now() < *until { return Ok(t.clone()); }
        }
        let (id, secret) = self.client().await?;
        let body = self.token_request(&[("grant_type", "client_credentials")], Some((&id, &secret))).await?;
        let (t, until) = Self::take_token(&body)?;
        *self.app_token.lock().unwrap() = Some((t.clone(), until));
        Ok(t)
    }

    async fn get(&self, path: &str) -> Result<Value, ProviderError> {
        let token = self.app_token().await?;
        let res = self.http.get(format!("{}{}", self.api, path)).bearer_auth(token).send().await.map_err(unavailable)?;
        match res.status().as_u16() {
            200 => res.json().await.map_err(unavailable),
            401 => { self.forget_tokens(); Err(ProviderError::Failed("Spotify: Token abgelaufen".into())) }
            404 | 400 => Err(ProviderError::NotFound),
            429 => Err(ProviderError::Failed("Spotify: zu viele Anfragen (Rate-Limit)".into())),
            s => Err(ProviderError::Failed(format!("Spotify Web API: HTTP {}", s))),
        }
    }

    pub async fn search(&self, query: &str, offset: u32) -> Result<SearchPage, ProviderError> {
        // artists and albums only with the first page
        let types = if offset == 0 { "track,artist,album" } else { "track" };
        let body = self.get(&format!("/search?type={}&limit={}&offset={}&q={}", types, PAGE, offset, enc(query))).await?;
        let tracks = &body["tracks"];
        let items: Vec<Track> = tracks["items"].as_array().map(|a| a.iter().filter_map(parse_track).collect()).unwrap_or_default();
        let total = tracks["total"].as_u64().unwrap_or(0);
        let next_offset = offset + PAGE;
        let next = (tracks["next"].is_string() || (next_offset as u64) < total).then_some(next_offset).filter(|n| *n <= 1000);
        let artists = body["artists"]["items"].as_array().map(|a| a.iter().filter_map(parse_artist).collect()).unwrap_or_default();
        let albums = body["albums"]["items"].as_array().map(|a| a.iter().filter_map(parse_album).collect()).unwrap_or_default();
        Ok(SearchPage { items, offset, next, artists, albums })
    }

    fn id_of<'a>(uri: &'a str, kind: &str) -> Result<&'a str, ProviderError> {
        uri.strip_prefix(&format!("spotify:{}:", kind)).filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()))
            .ok_or(ProviderError::NotFound)
    }

    /// An album and its songs (`GET /albums/{id}`; its tracks carry no album, it is added).
    pub async fn album(&self, uri: &str) -> Result<super::AlbumPage, ProviderError> {
        let v = self.get(&format!("/albums/{}", Self::id_of(uri, "album")?)).await?;
        let album = parse_album(&v).ok_or(ProviderError::NotFound)?;
        let tracks = v["tracks"]["items"].as_array().map(|a| a.iter().filter_map(|t| {
            let mut t = t.clone();
            t["album"] = serde_json::json!({ "name": v["name"], "images": v["images"] });
            parse_track(&t)
        }).collect()).unwrap_or_default();
        Ok(super::AlbumPage { album, tracks })
    }

    /// An artist, its albums and singles, and songs. `GET /artists/{id}/top-tracks` was
    /// removed in February 2026, so the songs come from a search for the artist.
    pub async fn artist(&self, uri: &str) -> Result<super::ArtistPage, ProviderError> {
        let id = Self::id_of(uri, "artist")?;
        let artist = parse_artist(&self.get(&format!("/artists/{}", id)).await?).ok_or(ProviderError::NotFound)?;
        let albums = match self.get(&format!("/artists/{}/albums?include_groups=album,single&limit=10", id)).await {
            Ok(v) => v["items"].as_array().map(|a| a.iter().filter_map(parse_album).collect()).unwrap_or_default(),
            Err(_) => vec![],
        };
        let q = format!("artist:\"{}\"", artist.name.replace('"', ""));
        let tracks = match self.get(&format!("/search?type=track&limit={}&q={}", PAGE, enc(&q))).await {
            Ok(v) => v["tracks"]["items"].as_array().map(|a| a.iter().filter_map(parse_track)
                // only songs where the artist takes part
                .filter(|t| t.artist.split(", ").any(|a| a == artist.name)).collect()).unwrap_or_default(),
            Err(_) => vec![],
        };
        Ok(super::ArtistPage { artist, albums, tracks })
    }

    pub async fn track(&self, uri: &str) -> Result<Track, ProviderError> {
        let id = uri.strip_prefix("spotify:track:").filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric()) && !id.is_empty())
            .ok_or(ProviderError::NotFound)?;
        parse_track(&self.get(&format!("/tracks/{}", id)).await?).ok_or(ProviderError::NotFound)
    }

    // --- the host's account -------------------------------------------------

    pub async fn authorize_url(&self, redirect: &str, state: &str, verifier: &str) -> Result<String, ProviderError> {
        let id = self.secret(secrets::SPOTIFY_CLIENT_ID).await
            .ok_or_else(|| ProviderError::NotConfigured("Zuerst die Client-ID der Spotify-App eintragen.".into()))?;
        Ok(format!("{}/authorize?client_id={}&response_type=code&redirect_uri={}&code_challenge_method=S256&code_challenge={}&state={}&scope={}",
                   self.accounts, enc(&id), enc(redirect), code_challenge(verifier), enc(state), enc(SCOPES)))
    }

    /// Exchanges the code of a finished login for tokens; stores the refresh token encrypted.
    pub async fn exchange_code(&self, code: &str, verifier: &str, redirect: &str) -> Result<(), ProviderError> {
        let id = self.secret(secrets::SPOTIFY_CLIENT_ID).await
            .ok_or_else(|| ProviderError::NotConfigured("Die Client-ID der Spotify-App fehlt.".into()))?;
        let body = self.token_request(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", redirect),
                                        ("client_id", &id), ("code_verifier", verifier)], None).await?;
        self.store_user_tokens(&body).await
    }

    async fn store_user_tokens(&self, body: &Value) -> Result<(), ProviderError> {
        let token = Self::take_token(body)?;
        if let Some(refresh) = body["refresh_token"].as_str() {
            let (s, r) = (self.secrets.clone(), refresh.to_string());
            rocket::tokio::task::spawn_blocking(move || s.set(secrets::SPOTIFY_REFRESH_TOKEN, &r)).await
                .map_err(|e| ProviderError::Failed(e.to_string()))?
                .map_err(|e| ProviderError::Failed(e.to_string()))?;
        }
        *self.user_token.lock().unwrap() = Some(token);
        Ok(())
    }

    async fn user_token(&self) -> Result<String, ProviderError> {
        if let Some((t, until)) = self.user_token.lock().unwrap().as_ref() {
            if Instant::now() < *until { return Ok(t.clone()); }
        }
        let not_connected = || ProviderError::NotConfigured("Kein Spotify-Konto verbunden (Admin > Party > Konto verbinden).".into());
        let refresh = self.secret(secrets::SPOTIFY_REFRESH_TOKEN).await.ok_or_else(not_connected)?;
        let id = self.secret(secrets::SPOTIFY_CLIENT_ID).await.ok_or_else(not_connected)?;
        let body = self.token_request(&[("grant_type", "refresh_token"), ("refresh_token", &refresh), ("client_id", &id)], None).await?;
        self.store_user_tokens(&body).await?;
        Ok(self.user_token.lock().unwrap().as_ref().map(|(t, _)| t.clone()).unwrap_or_default())
    }

    async fn get_user(&self, path: &str) -> Result<Value, ProviderError> {
        let token = self.user_token().await?;
        let res = self.http.get(format!("{}{}", self.api, path)).bearer_auth(token).send().await.map_err(unavailable)?;
        let status = res.status();
        if status.is_success() { return res.json().await.map_err(unavailable); }
        if status.as_u16() == 401 || status.as_u16() == 403 {
            *self.user_token.lock().unwrap() = None;
            return Err(ProviderError::NotConfigured("Spotify verweigert den Zugriff auf deine Playlists. Bitte das Konto neu verbinden.".into()));
        }
        Err(ProviderError::Failed(format!("Spotify Web API {}: HTTP {}", path, status)))
    }

    /// Playlists matching `query` (Web API search, no account needed).
    pub async fn search_playlists(&self, query: &str) -> Result<Vec<super::Playlist>, ProviderError> {
        let body = self.get(&format!("/search?type=playlist&limit={}&q={}", PAGE, enc(query))).await?;
        Ok(body["playlists"]["items"].as_array().map(|a| a.iter().filter_map(parse_playlist).collect()).unwrap_or_default())
    }

    /// The playlists of the connected account.
    pub async fn my_playlists(&self) -> Result<Vec<super::Playlist>, ProviderError> {
        let body = self.get_user("/me/playlists?limit=50").await?;
        Ok(body["items"].as_array().map(|a| a.iter().filter_map(parse_playlist).collect()).unwrap_or_default())
    }

    /// A playlist from `spotify:playlist:<id>` or an open.spotify.com link.
    pub async fn playlist(&self, input: &str) -> Result<super::Playlist, ProviderError> {
        let id = playlist_id(input).ok_or(ProviderError::NotFound)?;
        let uri = format!("spotify:playlist:{}", id);
        match self.get(&format!("/playlists/{}", id)).await {
            Ok(v) => Ok(parse_playlist(&v).unwrap_or(super::Playlist { uri: uri.clone(), name: uri, ..Default::default() })),
            // Spotify's own mixes and private playlists cannot be read with the app
            // token: the public oEmbed of the playlist page still has name and cover
            Err(ProviderError::NotFound) | Err(ProviderError::Failed(_)) => {
                let (name, image) = self.oembed(&id).await.unwrap_or((uri.clone(), None));
                Ok(super::Playlist { uri: uri.clone(), name, image_url: image, link: Some(format!("https://open.spotify.com/playlist/{}", id)), ..Default::default() })
            }
            Err(e) => Err(e),
        }
    }

    /// Name and cover of a playlist from the oEmbed of its page.
    pub async fn oembed(&self, id: &str) -> Option<(String, Option<String>)> {
        let url = format!("{}/oembed?url={}", self.web, enc(&format!("https://open.spotify.com/playlist/{}", id)));
        let v: Value = self.http.get(url).send().await.ok()?.error_for_status().ok()?.json().await.ok()?;
        let title = v["title"].as_str().filter(|t| !t.is_empty())?.to_string();
        Some((title, v["thumbnail_url"].as_str().map(str::to_string)))
    }

    async fn post_user(&self, path: &str, body: &Value) -> Result<Value, ProviderError> {
        let token = self.user_token().await?;
        let res = self.http.post(format!("{}{}", self.api, path)).bearer_auth(token).json(body).send().await.map_err(unavailable)?;
        let status = res.status();
        if status.is_success() { return Ok(res.json().await.unwrap_or(Value::Null)); }
        if status.as_u16() == 401 || status.as_u16() == 403 {
            *self.user_token.lock().unwrap() = None;
            return Err(ProviderError::NotConfigured("Spotify verweigert den Zugriff. Bitte das Konto neu verbinden.".into()));
        }
        Err(ProviderError::Failed(format!("Spotify Web API {}: HTTP {}", path, status)))
    }

    /// Creates a private playlist with the given songs; returns its link.
    pub async fn create_playlist(&self, name: &str, description: &str, uris: &[String]) -> Result<Option<String>, ProviderError> {
        let created = self.post_user("/me/playlists", &serde_json::json!({ "name": name, "description": description, "public": false })).await?;
        let id = created["id"].as_str().ok_or_else(|| ProviderError::Failed("Spotify: Playlist ohne id".into()))?.to_string();
        for chunk in uris.chunks(100) {
            self.post_user(&format!("/playlists/{}/items", enc(&id)), &serde_json::json!({ "uris": chunk })).await?;
        }
        Ok(created["external_urls"]["spotify"].as_str().map(str::to_string))
    }
}

/// The id of `spotify:playlist:<id>` or `https://open.spotify.com/playlist/<id>?si=...`.
pub fn playlist_id(input: &str) -> Option<String> {
    let s = input.trim();
    let id = s.strip_prefix("spotify:playlist:")
        .or_else(|| s.split("/playlist/").nth(1).map(|r| r.split(['?', '/', '#']).next().unwrap_or("")))?;
    (!id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric())).then(|| id.to_string())
}

/// A playlist object of the Web API (search results may contain null entries).
pub fn parse_playlist(v: &Value) -> Option<super::Playlist> {
    let uri = v["uri"].as_str().filter(|u| u.starts_with("spotify:playlist:"))?;
    // the track count moved from `tracks` to `items` in 2026; accept both
    let tracks = v["items"]["total"].as_u64().or(v["tracks"]["total"].as_u64()).map(|n| n as u32);
    Some(super::Playlist {
        uri: uri.to_string(),
        name: v["name"].as_str().unwrap_or("?").to_string(),
        owner: v["owner"]["display_name"].as_str().map(str::to_string),
        tracks,
        image_url: v["images"].as_array().and_then(|i| i.first()).and_then(|x| x["url"].as_str()).map(str::to_string),
        link: v["external_urls"]["spotify"].as_str().map(str::to_string),
    })
}

fn medium_image(images: &Value) -> Option<String> {
    let i = images.as_array()?;
    i.iter().find(|x| x["width"].as_u64().is_some_and(|w| w <= 320)).or(i.first()).and_then(|x| x["url"].as_str()).map(str::to_string)
}

pub fn parse_artist(v: &Value) -> Option<super::Artist> {
    let uri = v["uri"].as_str().filter(|u| u.starts_with("spotify:artist:"))?;
    Some(super::Artist { uri: uri.into(), name: v["name"].as_str().unwrap_or("?").into(), image_url: medium_image(&v["images"]) })
}

pub fn parse_album(v: &Value) -> Option<super::Album> {
    let uri = v["uri"].as_str().filter(|u| u.starts_with("spotify:album:"))?;
    let artists: Vec<&str> = v["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect()).unwrap_or_default();
    Some(super::Album {
        uri: uri.into(),
        name: v["name"].as_str().unwrap_or("?").into(),
        artist: artists.join(", "),
        image_url: medium_image(&v["images"]),
        year: v["release_date"].as_str().and_then(|d| d.get(0..4)).map(str::to_string),
    })
}

/// A track object of the Web API.
pub fn parse_track(v: &Value) -> Option<Track> {
    let uri = v["uri"].as_str()?;
    if !uri.starts_with("spotify:track:") { return None; }
    let artists: Vec<&str> = v["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect()).unwrap_or_default();
    // images are sorted largest first; take a medium one
    let images = v["album"]["images"].as_array();
    let image = images.and_then(|i| i.iter().find(|x| x["width"].as_u64().is_some_and(|w| w <= 320)).or(i.first()))
        .and_then(|x| x["url"].as_str()).map(str::to_string);
    Some(Track {
        uri: uri.to_string(),
        title: v["name"].as_str().unwrap_or("?").to_string(),
        artist: artists.join(", "),
        album: v["album"]["name"].as_str().unwrap_or("").to_string(),
        image_url: image,
        duration_ms: v["duration_ms"].as_u64().unwrap_or(0) as u32,
        link: v["external_urls"]["spotify"].as_str().map(str::to_string),
    })
}

#[cfg(test)]
pub mod tests {
    //! Against a mock of the Web API (a Rocket server on a free port).
    use super::*;
    use crate::test_util::TestDb;
    use rocket::form::Form;
    use rocket::serde::json::Json;
    use rocket::{get, post, routes, FromForm, State};
    use std::sync::Mutex as StdMutex;

    #[derive(Default)]
    pub struct Seen(pub StdMutex<Vec<String>>);

    #[derive(FromForm, Debug)]
    struct TokenForm {
        grant_type: String,
        code: Option<String>,
        code_verifier: Option<String>,
        refresh_token: Option<String>,
        client_id: Option<String>,
    }

    pub struct Auth<'r>(Option<&'r str>);
    #[rocket::async_trait]
    impl<'r> rocket::request::FromRequest<'r> for Auth<'r> {
        type Error = ();
        async fn from_request(req: &'r rocket::Request<'_>) -> rocket::request::Outcome<Self, ()> {
            rocket::request::Outcome::Success(Auth(req.headers().get_one("Authorization")))
        }
    }

    #[post("/api/token", data = "<f>")]
    fn token(f: Form<TokenForm>, auth: Auth<'_>, seen: &State<Arc<Seen>>) -> Result<Json<Value>, rocket::http::Status> {
        seen.0.lock().unwrap().push(format!("token {}", f.grant_type));
        match f.grant_type.as_str() {
            // "id:secret" in base64
            "client_credentials" if auth.0 == Some("Basic aWQ6c2VjcmV0") =>
                Ok(Json(serde_json::json!({"access_token": "app-token", "token_type": "bearer", "expires_in": 3600}))),
            "authorization_code" if f.code.as_deref() == Some("the-code") && f.client_id.as_deref() == Some("id")
                && f.code_verifier.as_ref().is_some_and(|v| v.len() >= 43) =>
                Ok(Json(serde_json::json!({"access_token": "user-token", "expires_in": 3600, "refresh_token": "refresh-1"}))),
            "refresh_token" if f.refresh_token.as_deref() == Some("refresh-1") =>
                Ok(Json(serde_json::json!({"access_token": "user-token", "expires_in": 3600}))),
            _ => Err(rocket::http::Status::BadRequest),
        }
    }

    fn track_json(n: u32) -> Value {
        serde_json::json!({"uri": format!("spotify:track:abc{}", n), "name": format!("Song {}", n), "duration_ms": 180000,
            "artists": [{"name": "Band A"}, {"name": "Band B"}],
            "album": {"name": "Album", "images": [{"url": "https://i/640", "width": 640}, {"url": "https://i/300", "width": 300}]},
            "external_urls": {"spotify": format!("https://open.spotify.com/track/abc{}", n)}})
    }

    #[get("/v1/search?<q>&<offset>&<limit>", rank = 1)]
    fn search(q: &str, offset: u32, limit: u32, auth: Auth<'_>, seen: &State<Arc<Seen>>) -> Result<Json<Value>, rocket::http::Status> {
        if auth.0 != Some("Bearer app-token") { return Err(rocket::http::Status::Unauthorized); }
        seen.0.lock().unwrap().push(format!("search {} {} {}", q, offset, limit));
        let items: Vec<Value> = (offset..offset + limit).map(track_json).collect();
        Ok(Json(serde_json::json!({"tracks": {"items": items, "total": 15, "next": null},
            "artists": {"items": [null, {"uri": "spotify:artist:a1", "name": "Band A", "images": [{"url": "https://i/a1", "width": 300}]}]},
            "albums": {"items": [{"uri": "spotify:album:al1", "name": "Album", "artists": [{"name": "Band A"}], "release_date": "1999-03-01", "images": []}]}})))
    }

    #[get("/v1/search?<q>&<type>", rank = 2)]
    fn search_playlists(q: &str, r#type: &str) -> Json<Value> {
        if r#type == "track" {
            // songs of an artist (no offset)
            return Json(serde_json::json!({"tracks": {"items": [track_json(1), {"uri": "spotify:track:other", "name": "Fremd",
                "artists": [{"name": "Wer anders"}], "album": {"name": "x"}}]}}));
        }
        assert_eq!(r#type, "playlist");
        Json(serde_json::json!({"playlists": {"items": [null,
            {"uri": "spotify:playlist:p1", "name": format!("{} Mix", q), "owner": {"display_name": "Spotify"},
             "items": {"total": 50}, "images": [{"url": "https://i/p1"}], "external_urls": {"spotify": "https://open.spotify.com/playlist/p1"}}]}}))
    }

    #[get("/v1/me/playlists?<limit>")]
    fn my_playlists(limit: u32, auth: Auth<'_>) -> Result<Json<Value>, rocket::http::Status> {
        if auth.0 != Some("Bearer user-token") { return Err(rocket::http::Status::Forbidden); }
        assert_eq!(limit, 50);
        Ok(Json(serde_json::json!({"items": [{"uri": "spotify:playlist:mine", "name": "Meine Party", "tracks": {"total": 12}}]})))
    }

    #[get("/oembed?<url>")]
    fn oembed(url: &str) -> Result<Json<Value>, rocket::http::Status> {
        if url.ends_with("/playlist/mix1") { Ok(Json(serde_json::json!({"title": "Synthwave Mix", "thumbnail_url": "https://i/mix"}))) }
        else { Err(rocket::http::Status::NotFound) }
    }

    #[get("/v1/albums/<id>")]
    fn album(id: &str) -> Result<Json<Value>, rocket::http::Status> {
        if id != "al1" { return Err(rocket::http::Status::NotFound); }
        Ok(Json(serde_json::json!({"uri": "spotify:album:al1", "name": "Album", "artists": [{"name": "Band A"}], "release_date": "1999",
            "images": [{"url": "https://i/al1", "width": 300}],
            "tracks": {"items": [{"uri": "spotify:track:t1", "name": "Eins", "duration_ms": 1000, "artists": [{"name": "Band A"}]}]}})))
    }

    #[get("/v1/artists/<id>")]
    fn artist(id: &str) -> Result<Json<Value>, rocket::http::Status> {
        if id != "a1" { return Err(rocket::http::Status::NotFound); }
        Ok(Json(serde_json::json!({"uri": "spotify:artist:a1", "name": "Band A", "images": []})))
    }

    #[get("/v1/artists/<id>/albums?<include_groups>&<limit>")]
    fn artist_albums(id: &str, include_groups: &str, limit: u32) -> Json<Value> {
        assert_eq!((id, include_groups, limit), ("a1", "album,single", 10));
        Json(serde_json::json!({"items": [{"uri": "spotify:album:al1", "name": "Album", "artists": [{"name": "Band A"}], "images": []}]}))
    }

    #[get("/v1/tracks/<id>")]
    fn track(id: &str) -> Result<Json<Value>, rocket::http::Status> {
        if id == "abc7" { Ok(Json(track_json(7))) } else { Err(rocket::http::Status::NotFound) }
    }

    #[post("/v1/me/playlists", data = "<body>")]
    fn create(body: Json<Value>, auth: Auth<'_>, seen: &State<Arc<Seen>>) -> Result<Json<Value>, rocket::http::Status> {
        if auth.0 != Some("Bearer user-token") { return Err(rocket::http::Status::Unauthorized); }
        seen.0.lock().unwrap().push(format!("create {} public={}", body["name"].as_str().unwrap(), body["public"]));
        Ok(Json(serde_json::json!({"id": "pl1", "external_urls": {"spotify": "https://open.spotify.com/playlist/pl1"}})))
    }

    #[post("/v1/playlists/<id>/items", data = "<body>")]
    fn items(id: &str, body: Json<Value>, seen: &State<Arc<Seen>>) -> Json<Value> {
        seen.0.lock().unwrap().push(format!("items {} {}", id, body["uris"].as_array().unwrap().len()));
        Json(serde_json::json!({"snapshot_id": "s"}))
    }

    /// Starts the mock; returns its base URL and what it was asked.
    pub async fn mock() -> (String, Arc<Seen>) {
        let seen = Arc::new(Seen::default());
        let port = crate::test_util::free_port();
        let figment = rocket::Config::figment().merge(("port", port)).merge(("address", "127.0.0.1")).merge(("log_level", "off"));
        let rocket = rocket::custom(figment).manage(seen.clone()).mount("/", routes![token, oembed, search, search_playlists, my_playlists, album, artist, artist_albums, track, create, items]);
        rocket::tokio::spawn(async move { let _ = rocket.launch().await; });
        let base = format!("http://127.0.0.1:{}", port);
        for _ in 0..50 {
            if rocket::tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() { break; }
            rocket::tokio::time::sleep(Duration::from_millis(50)).await;
        }
        (base, seen)
    }

    fn web(db: &TestDb, base: &str) -> SpotifyWeb {
        let s = Arc::new(Secrets::new([3; 32], &db.uri));
        SpotifyWeb::with_urls(s, base, &format!("{}/v1", base))
    }

    #[rocket::async_test]
    async fn search_needs_credentials_and_maps_tracks() {
        let db = TestDb::new();
        let (base, _) = mock().await;
        let w = web(&db, &base);
        assert!(matches!(w.search("x", 0).await, Err(ProviderError::NotConfigured(_))));
        w.secrets.set(secrets::SPOTIFY_CLIENT_ID, "id").unwrap();
        w.secrets.set(secrets::SPOTIFY_CLIENT_SECRET, "secret").unwrap();
        let page = w.search("daft punk", 0).await.unwrap();
        assert_eq!((page.items.len(), page.next), (10, Some(10)));
        let t = &page.items[2];
        assert_eq!(t.uri, "spotify:track:abc2");
        assert_eq!(t.artist, "Band A, Band B");
        assert_eq!(t.image_url.as_deref(), Some("https://i/300"));
        assert_eq!(t.link.as_deref(), Some("https://open.spotify.com/track/abc2"));
        assert_eq!(w.search("daft punk", 10).await.unwrap().next, None, "15 results in total");
        assert_eq!(page.artists, [crate::party::Artist { uri: "spotify:artist:a1".into(), name: "Band A".into(), image_url: Some("https://i/a1".into()) }]);
        assert_eq!((page.albums[0].year.as_deref(), page.albums[0].artist.as_str()), (Some("1999"), "Band A"));

        let album = w.album("spotify:album:al1").await.unwrap();
        assert_eq!((album.tracks[0].title.as_str(), album.tracks[0].album.as_str()), ("Eins", "Album"));
        assert_eq!(album.tracks[0].image_url.as_deref(), Some("https://i/al1"), "cover of the album");
        assert_eq!(w.album("spotify:album:zz").await, Err(ProviderError::NotFound));
        let artist = w.artist("spotify:artist:a1").await.unwrap();
        assert_eq!(artist.albums.len(), 1);
        assert_eq!(artist.tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Song 1"], "only songs of the artist");

        assert_eq!(w.track("spotify:track:abc7").await.unwrap().title, "Song 7");
        assert_eq!(w.track("spotify:track:nope").await, Err(ProviderError::NotFound));
        assert_eq!(w.track("spotify:track:../x").await, Err(ProviderError::NotFound));

        w.secrets.set(secrets::SPOTIFY_CLIENT_SECRET, "wrong").unwrap();
        w.forget_tokens();
        assert!(matches!(w.search("x", 0).await, Err(ProviderError::NotConfigured(_))));
    }

    #[rocket::async_test]
    async fn pkce_login_and_playlist_export() {
        let db = TestDb::new();
        let (base, seen) = mock().await;
        let w = web(&db, &base);
        assert!(w.authorize_url("http://127.0.0.1:8000/cb", "st", "v").await.is_err(), "client id missing");
        w.secrets.set(secrets::SPOTIFY_CLIENT_ID, "id").unwrap();
        let verifier = random_token(48);
        let url = w.authorize_url("http://127.0.0.1:8000/cb", "st", &verifier).await.unwrap();
        assert!(url.starts_with(&format!("{}/authorize?client_id=id&response_type=code&redirect_uri=http%3A%2F%2F127.0.0.1%3A8000%2Fcb", base)));
        assert!(url.contains(&format!("code_challenge={}", code_challenge(&verifier))));
        assert!(url.contains("scope=playlist-modify-private%20playlist-modify-public"));

        assert!(matches!(w.create_playlist("x", "", &[]).await, Err(ProviderError::NotConfigured(_))), "no account yet");
        assert!(w.exchange_code("bad", &verifier, "http://127.0.0.1:8000/cb").await.is_err());
        w.exchange_code("the-code", &verifier, "http://127.0.0.1:8000/cb").await.unwrap();
        assert_eq!(w.secrets.get(secrets::SPOTIFY_REFRESH_TOKEN).as_deref(), Some("refresh-1"));

        // playlists: search (app token), own ones (account), pasted links
        w.secrets.set(secrets::SPOTIFY_CLIENT_SECRET, "secret").unwrap();
        let found = w.search_playlists("lan").await.unwrap();
        assert_eq!(found.len(), 1, "null entries are skipped");
        assert_eq!((found[0].name.as_str(), found[0].tracks, found[0].owner.as_deref()), ("lan Mix", Some(50), Some("Spotify")));
        let mine = w.my_playlists().await.unwrap();
        assert_eq!((mine[0].uri.as_str(), mine[0].tracks), ("spotify:playlist:mine", Some(12)));
        let pasted = w.playlist("https://open.spotify.com/playlist/37i9dQZF1DX?si=abc").await.unwrap();
        assert_eq!(pasted.uri, "spotify:playlist:37i9dQZF1DX", "unknown to the mock: kept by id");
        let mix = w.playlist("spotify:playlist:mix1").await.unwrap();
        assert_eq!((mix.name.as_str(), mix.image_url.as_deref()), ("Synthwave Mix", Some("https://i/mix")), "name from oEmbed");
        assert!(w.playlist("https://example.com/x").await.is_err());

        // 150 songs: two requests of at most 100
        let uris: Vec<String> = (0..150).map(|n| format!("spotify:track:t{}", n)).collect();
        w.forget_tokens(); // uses the stored refresh token
        let link = w.create_playlist("LAN 2026", "test", &uris).await.unwrap();
        assert_eq!(link.as_deref(), Some("https://open.spotify.com/playlist/pl1"));
        let calls: Vec<String> = seen.0.lock().unwrap().iter().filter(|c| !c.starts_with("token")).cloned().collect();
        assert_eq!(calls.iter().filter(|c| !c.starts_with("search")).cloned().collect::<Vec<_>>(),
                   ["create LAN 2026 public=false", "items pl1 100", "items pl1 50"]);
    }

    #[test]
    fn pkce_challenge_matches_rfc_example() {
        // RFC 7636, appendix B
        assert_eq!(code_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        assert_eq!(random_token(48).len(), 64);
        assert_eq!(enc("a b/ä"), "a%20b%2F%C3%A4");
    }
}
