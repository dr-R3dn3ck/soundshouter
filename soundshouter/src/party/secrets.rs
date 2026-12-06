//! Credentials of the music services (Spotify client id/secret and OAuth refresh token,
//! Cider app token), stored encrypted in the `party_secret` table.
//!
//! Never passwords: the host only enters API keys and tokens he can revoke at any time.
//! The values are encrypted with ChaCha20-Poly1305; the 256 bit key lives in a file
//! (default `party.key` in the configuration folder, mode 0600), not in the database,
//! so a copied database (backup) does not reveal the tokens. Without the key file the
//! stored values cannot be read any more and have to be entered again.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use diesel::prelude::*;
use diesel::sql_types::Text;

/// Names of the values that may be stored.
pub const SPOTIFY_CLIENT_ID: &str = "spotify_client_id";
pub const SPOTIFY_CLIENT_SECRET: &str = "spotify_client_secret";
pub const SPOTIFY_REFRESH_TOKEN: &str = "spotify_refresh_token";
pub const CIDER_APP_TOKEN: &str = "cider_app_token";
pub const SOLOIST_API_KEY: &str = "soloist_api_key";

/// Encrypts and decrypts with the party key, reads and writes `party_secret`.
pub struct Secrets {
    cipher: ChaCha20Poly1305,
    db_uri: String,
}

#[derive(QueryableByName)]
struct Row {
    #[diesel(sql_type = Text)]
    value: String,
}

#[derive(QueryableByName)]
struct NameRow {
    #[diesel(sql_type = Text)]
    name: String,
}

impl Secrets {
    pub fn new(key: [u8; 32], db_uri: &str) -> Self {
        Secrets { cipher: ChaCha20Poly1305::new(Key::from_slice(&key)), db_uri: db_uri.to_string() }
    }

    /// Loads the key from `path`, or creates a new random key there (mode 0600).
    pub fn from_key_file(path: &Path, db_uri: &str) -> io::Result<Self> {
        Ok(Self::new(load_or_create_key(path)?, db_uri))
    }

    pub fn encrypt(&self, name: &str, plain: &str) -> String {
        let nonce: [u8; 12] = rand::random();
        let mut out = nonce.to_vec();
        out.extend(self.cipher.encrypt(Nonce::from_slice(&nonce), Payload { msg: plain.as_bytes(), aad: name.as_bytes() })
            .expect("encryption does not fail"));
        B64.encode(out)
    }

    /// None if the value was encrypted with another key or for another name.
    pub fn decrypt(&self, name: &str, stored: &str) -> Option<String> {
        let raw = B64.decode(stored).ok()?;
        if raw.len() < 12 + 16 { return None; }
        let (nonce, data) = raw.split_at(12);
        let plain = self.cipher.decrypt(Nonce::from_slice(nonce), Payload { msg: data, aad: name.as_bytes() }).ok()?;
        String::from_utf8(plain).ok()
    }

    fn conn(&self) -> QueryResult<SqliteConnection> {
        let mut c = SqliteConnection::establish(&self.db_uri)
            .map_err(|e| diesel::result::Error::QueryBuilderError(e.to_string().into()))?;
        crate::db::configure_connection(&mut c)?;
        Ok(c)
    }

    /// The stored value; None if missing or unreadable (other key).
    pub fn get(&self, name: &str) -> Option<String> {
        let rows: Vec<Row> = diesel::sql_query("SELECT value FROM party_secret WHERE name = ?")
            .bind::<Text, _>(name).load(&mut self.conn().ok()?).ok()?;
        rows.first().and_then(|r| self.decrypt(name, &r.value))
    }

    /// Stores a value; an empty value deletes it.
    pub fn set(&self, name: &str, value: &str) -> QueryResult<()> {
        let c = &mut self.conn()?;
        if value.is_empty() {
            diesel::sql_query("DELETE FROM party_secret WHERE name = ?").bind::<Text, _>(name).execute(c)?;
        } else {
            diesel::sql_query("INSERT INTO party_secret (name, value) VALUES (?1, ?2) \
                               ON CONFLICT(name) DO UPDATE SET value = ?2, updated_at = CURRENT_TIMESTAMP")
                .bind::<Text, _>(name).bind::<Text, _>(self.encrypt(name, value)).execute(c)?;
        }
        Ok(())
    }

    /// Names of the values that are stored and readable with this key.
    pub fn stored(&self) -> Vec<String> {
        let Ok(mut c) = self.conn() else { return vec![] };
        let names: Vec<NameRow> = diesel::sql_query("SELECT name FROM party_secret ORDER BY name")
            .load(&mut c).unwrap_or_default();
        names.into_iter().map(|n| n.name).filter(|n| self.get(n).is_some()).collect()
    }
}

/// Reads 64 hex characters from the key file, or writes a new random key.
pub fn load_or_create_key(path: &Path) -> io::Result<[u8; 32]> {
    if path.exists() {
        let text = fs::read_to_string(path)?;
        return parse_key(text.trim()).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData,
            format!("{}: expected 64 hex characters", path.display())));
    }
    let key: [u8; 32] = rand::random();
    if let Some(parent) = path.parent() { fs::create_dir_all(parent)?; }
    let hex: String = key.iter().map(|b| format!("{:02x}", b)).collect();
    write_private(path, &(hex + "\n"))?;
    log::info!("party: new key for stored credentials in {}", path.display());
    Ok(key)
}

fn parse_key(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 { return None; }
    let mut key = [0u8; 32];
    for (i, k) in key.iter_mut().enumerate() {
        *k = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(key)
}

#[cfg(unix)]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(text.as_bytes())
}

#[cfg(not(unix))]
fn write_private(path: &Path, text: &str) -> io::Result<()> {
    fs::write(path, text)
}

/// Default key file: next to the database (used when the config names none and the
/// configuration folder is unknown, e.g. in tests).
pub fn default_key_path(db_uri: &str) -> PathBuf {
    Path::new(db_uri).parent().map(|p| p.join("party.key")).unwrap_or_else(|| PathBuf::from("party.key"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TestDb;

    #[test]
    fn values_are_stored_encrypted_and_read_back() {
        let db = TestDb::new();
        let s = Secrets::new([7; 32], &db.uri);
        s.set(SPOTIFY_CLIENT_SECRET, "geheim-123").unwrap();
        assert_eq!(s.get(SPOTIFY_CLIENT_SECRET).as_deref(), Some("geheim-123"));
        assert_eq!(s.stored(), vec![SPOTIFY_CLIENT_SECRET.to_string()]);

        // the database only holds ciphertext
        #[derive(QueryableByName)]
        struct V { #[diesel(sql_type = Text)] value: String }
        let rows: Vec<V> = diesel::sql_query("SELECT value FROM party_secret").load(&mut db.conn()).unwrap();
        assert!(!rows[0].value.contains("geheim"));

        // another key cannot read it, and a value cannot be moved to another name
        assert_eq!(Secrets::new([8; 32], &db.uri).get(SPOTIFY_CLIENT_SECRET), None);
        assert_eq!(s.decrypt(CIDER_APP_TOKEN, &rows[0].value), None);

        s.set(SPOTIFY_CLIENT_SECRET, "neu").unwrap();
        assert_eq!(s.get(SPOTIFY_CLIENT_SECRET).as_deref(), Some("neu"));
        s.set(SPOTIFY_CLIENT_SECRET, "").unwrap();
        assert_eq!(s.get(SPOTIFY_CLIENT_SECRET), None);
        assert!(s.stored().is_empty());
    }

    #[test]
    fn same_value_encrypts_differently_each_time() {
        let s = Secrets::new([1; 32], "unused");
        assert_ne!(s.encrypt("a", "x"), s.encrypt("a", "x"));
        assert_eq!(s.decrypt("a", "kaputt"), None);
    }

    #[test]
    fn key_file_is_created_once_and_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("party.key");
        let k1 = load_or_create_key(&path).unwrap();
        let k2 = load_or_create_key(&path).unwrap();
        assert_eq!(k1, k2);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        fs::write(&path, "zu kurz").unwrap();
        assert!(load_or_create_key(&path).is_err());
    }
}
