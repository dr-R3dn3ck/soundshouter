//! The party queue in SQLite: requests, votes, what is playing and what was played.
//!
//! Rules: a song is in the queue at most once (requesting it again counts as a vote),
//! one vote per nickname and song (the requester has voted), at most N open requests
//! per nickname. Order: most votes first, then who asked first.

use diesel::prelude::*;
use diesel::sql_types::{BigInt, Bool, Integer, Nullable, Text};
use rocket::serde::Serialize;
use utoipa::ToSchema;

use super::{clip, Track};

/// A requested song in the queue (or the one playing / played).
#[derive(QueryableByName, Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct Entry {
    #[diesel(sql_type = Integer)]
    pub id: i32,
    #[diesel(sql_type = Text)]
    pub uri: String,
    #[diesel(sql_type = Text)]
    pub title: String,
    #[diesel(sql_type = Text)]
    pub artist: String,
    #[diesel(sql_type = Text)]
    pub album: String,
    #[diesel(sql_type = Nullable<Text>)]
    pub image_url: Option<String>,
    #[diesel(sql_type = Integer)]
    pub duration_ms: i32,
    #[diesel(sql_type = Nullable<Text>)]
    pub link: Option<String>,
    #[diesel(sql_type = Text)]
    pub requested_by: String,
    /// votes for the song
    #[diesel(sql_type = BigInt)]
    pub votes: i64,
    /// votes against it (enough of them vote it out)
    #[diesel(sql_type = BigInt)]
    pub downvotes: i64,
    /// the nickname of `?me=` has voted for it
    #[diesel(sql_type = Bool)]
    pub voted: bool,
    /// the nickname of `?me=` has voted against it
    #[diesel(sql_type = Bool)]
    pub downvoted: bool,
    #[diesel(sql_type = Nullable<Text>)]
    pub played_at: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum StoreError {
    /// too many open requests of this nickname (the limit)
    TooManyOpen(u32),
    NotFound,
    Db(String),
}

impl From<diesel::result::Error> for StoreError {
    fn from(e: diesel::result::Error) -> Self { StoreError::Db(e.to_string()) }
}

/// Result of a request.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct Requested {
    pub id: i32,
    /// the song was in the queue already: the request counted as a vote
    pub duplicate: bool,
}

const ENTRY_COLUMNS: &str = "t.id, t.uri, t.title, t.artist, t.album, t.image_url, t.duration_ms, t.link, \
    t.requested_by, t.played_at, \
    (SELECT COUNT(*) FROM party_vote v WHERE v.track_id = t.id AND v.value > 0) AS votes, \
    (SELECT COUNT(*) FROM party_vote v WHERE v.track_id = t.id AND v.value < 0) AS downvotes, \
    EXISTS(SELECT 1 FROM party_vote v WHERE v.track_id = t.id AND v.nick = ?1 AND v.value > 0) AS voted, \
    EXISTS(SELECT 1 FROM party_vote v WHERE v.track_id = t.id AND v.nick = ?1 AND v.value < 0) AS downvoted";

#[derive(QueryableByName)]
struct Id {
    #[diesel(sql_type = Integer)]
    id: i32,
}

#[derive(QueryableByName)]
struct Count {
    #[diesel(sql_type = BigInt)]
    n: i64,
}

fn find_open(c: &mut SqliteConnection, uri: &str) -> QueryResult<Option<i32>> {
    let rows: Vec<Id> = diesel::sql_query("SELECT id FROM party_track WHERE uri = ? AND status IN ('queued', 'playing') LIMIT 1")
        .bind::<Text, _>(uri).load(c)?;
    Ok(rows.first().map(|r| r.id))
}

/// Open (queued) requests of a nickname.
pub fn open_requests(c: &mut SqliteConnection, nick: &str) -> QueryResult<i64> {
    let rows: Vec<Count> = diesel::sql_query("SELECT COUNT(*) AS n FROM party_track WHERE status = 'queued' AND requested_by = ? COLLATE NOCASE")
        .bind::<Text, _>(nick).load(c)?;
    Ok(rows.first().map(|r| r.n).unwrap_or(0))
}

/// Requests a song for `nick`. `max_open` 0 = no limit.
pub fn request(c: &mut SqliteConnection, provider: &str, track: &Track, nick: &str, max_open: u32) -> Result<Requested, StoreError> {
    c.immediate_transaction(|c| {
        if let Some(id) = find_open(c, &track.uri)? {
            add_vote(c, id, nick)?;
            return Ok(Requested { id, duplicate: true });
        }
        if max_open > 0 && open_requests(c, nick)? >= max_open as i64 {
            return Err(StoreError::TooManyOpen(max_open));
        }
        let rows: Vec<Id> = diesel::sql_query("INSERT INTO party_track (provider, uri, title, artist, album, image_url, duration_ms, link, requested_by) \
                                               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id")
            .bind::<Text, _>(provider)
            .bind::<Text, _>(clip(&track.uri, 200))
            .bind::<Text, _>(clip(&track.title, 200))
            .bind::<Text, _>(clip(&track.artist, 200))
            .bind::<Text, _>(clip(&track.album, 200))
            .bind::<Nullable<Text>, _>(track.image_url.as_deref().map(|u| clip(u, 500)))
            .bind::<Integer, _>(track.duration_ms.min(i32::MAX as u32) as i32)
            .bind::<Nullable<Text>, _>(track.link.as_deref().map(|u| clip(u, 500)))
            .bind::<Text, _>(nick)
            .load(c)?;
        let id = rows.first().ok_or(StoreError::Db("insert returned nothing".into()))?.id;
        add_vote(c, id, nick)?;
        Ok(Requested { id, duplicate: false })
    })
}

fn add_vote(c: &mut SqliteConnection, id: i32, nick: &str) -> QueryResult<usize> {
    set_vote(c, id, nick, 1)
}

/// Sets the vote of `nick` (+1 or -1); returns 0 if it was so already.
fn set_vote(c: &mut SqliteConnection, id: i32, nick: &str, value: i32) -> QueryResult<usize> {
    diesel::sql_query("INSERT INTO party_vote (track_id, nick, value) VALUES (?1, ?2, ?3) \
                       ON CONFLICT(track_id, nick) DO UPDATE SET value = ?3 WHERE value <> ?3")
        .bind::<Integer, _>(id).bind::<Text, _>(nick).bind::<Integer, _>(value).execute(c)
}

fn status_of(c: &mut SqliteConnection, id: i32) -> QueryResult<Option<String>> {
    #[derive(QueryableByName)]
    struct S { #[diesel(sql_type = Text)] status: String }
    let rows: Vec<S> = diesel::sql_query("SELECT status FROM party_track WHERE id = ?").bind::<Integer, _>(id).load(c)?;
    Ok(rows.into_iter().next().map(|r| r.status))
}

fn is_open(c: &mut SqliteConnection, id: i32) -> QueryResult<bool> {
    Ok(matches!(status_of(c, id)?.as_deref(), Some("queued") | Some("playing")))
}

/// Votes for a queued or playing song; returns false if `nick` had voted for it already.
pub fn vote(c: &mut SqliteConnection, id: i32, nick: &str) -> Result<bool, StoreError> {
    if !is_open(c, id)? { return Err(StoreError::NotFound); }
    Ok(add_vote(c, id, nick)? > 0)
}

/// Result of a vote against a song.
#[derive(Serialize, ToSchema, Debug, Clone, PartialEq)]
pub struct Downvoted {
    /// votes against it now
    pub downvotes: i64,
    /// it was voted out of the queue
    pub removed: bool,
}

/// Downvotes against a song.
pub fn downvotes(c: &mut SqliteConnection, id: i32) -> QueryResult<i64> {
    let rows: Vec<Count> = diesel::sql_query("SELECT COUNT(*) AS n FROM party_vote WHERE track_id = ? AND value < 0")
        .bind::<Integer, _>(id).load(c)?;
    Ok(rows.first().map(|r| r.n).unwrap_or(0))
}

/// Votes against a queued or playing song. A queued song with `threshold` downvotes
/// leaves the queue (0 = never); a playing one is handled by the engine.
pub fn downvote(c: &mut SqliteConnection, id: i32, nick: &str, threshold: u32) -> Result<Downvoted, StoreError> {
    c.immediate_transaction(|c| {
        let status = status_of(c, id)?;
        if !matches!(status.as_deref(), Some("queued") | Some("playing")) { return Err(StoreError::NotFound); }
        set_vote(c, id, nick, -1)?;
        let n = downvotes(c, id)?;
        let removed = status.as_deref() == Some("queued") && threshold > 0 && n >= threshold as i64;
        if removed {
            diesel::sql_query("UPDATE party_track SET status = 'removed' WHERE id = ?").bind::<Integer, _>(id).execute(c)?;
        }
        Ok(Downvoted { downvotes: n, removed })
    })
}

/// Takes a vote (for or against) back; returns false if there was none.
pub fn unvote(c: &mut SqliteConnection, id: i32, nick: &str) -> Result<bool, StoreError> {
    if !is_open(c, id)? { return Err(StoreError::NotFound); }
    Ok(diesel::sql_query("DELETE FROM party_vote WHERE track_id = ? AND nick = ?")
        .bind::<Integer, _>(id).bind::<Text, _>(nick).execute(c)? > 0)
}

/// The queue in playing order; `voted` refers to `me`.
pub fn queue(c: &mut SqliteConnection, me: &str) -> QueryResult<Vec<Entry>> {
    diesel::sql_query(format!("SELECT {} FROM party_track t WHERE t.status = 'queued' ORDER BY votes - downvotes DESC, t.id ASC", ENTRY_COLUMNS))
        .bind::<Text, _>(me).load(c)
}

/// The request that is playing, if any.
pub fn playing(c: &mut SqliteConnection, me: &str) -> QueryResult<Option<Entry>> {
    let rows: Vec<Entry> = diesel::sql_query(format!("SELECT {} FROM party_track t WHERE t.status = 'playing' ORDER BY t.id DESC LIMIT 1", ENTRY_COLUMNS))
        .bind::<Text, _>(me).load(c)?;
    Ok(rows.into_iter().next())
}

/// Played requests, oldest first (history, playlist export).
pub fn history(c: &mut SqliteConnection, limit: i64) -> QueryResult<Vec<Entry>> {
    diesel::sql_query(format!("SELECT * FROM (SELECT {} FROM party_track t WHERE t.status = 'played' \
                               ORDER BY t.played_at DESC, t.id DESC LIMIT ?2) ORDER BY played_at ASC, id ASC", ENTRY_COLUMNS))
        .bind::<Text, _>("").bind::<BigInt, _>(limit).load(c)
}

/// The next song to play.
pub fn next(c: &mut SqliteConnection) -> QueryResult<Option<Entry>> {
    Ok(queue(c, "")?.into_iter().next())
}

/// Marks a request as playing (and any other playing one as played).
pub fn start(c: &mut SqliteConnection, id: i32) -> QueryResult<()> {
    c.immediate_transaction(|c| {
        diesel::sql_query("UPDATE party_track SET status = 'played', played_at = CURRENT_TIMESTAMP WHERE status = 'playing' AND id <> ?")
            .bind::<Integer, _>(id).execute(c)?;
        diesel::sql_query("UPDATE party_track SET status = 'playing' WHERE id = ?").bind::<Integer, _>(id).execute(c)?;
        Ok(())
    })
}

/// The song has ended (or was skipped).
pub fn finish(c: &mut SqliteConnection, id: i32) -> QueryResult<()> {
    diesel::sql_query("UPDATE party_track SET status = 'played', played_at = CURRENT_TIMESTAMP WHERE id = ? AND status = 'playing'")
        .bind::<Integer, _>(id).execute(c).map(|_| ())
}

/// Removes a queued request (admin).
pub fn remove(c: &mut SqliteConnection, id: i32) -> Result<(), StoreError> {
    let n = diesel::sql_query("UPDATE party_track SET status = 'removed' WHERE id = ? AND status = 'queued'")
        .bind::<Integer, _>(id).execute(c)?;
    if n == 0 { Err(StoreError::NotFound) } else { Ok(()) }
}

/// Removes all queued requests (admin); returns how many.
pub fn clear(c: &mut SqliteConnection) -> QueryResult<usize> {
    diesel::sql_query("UPDATE party_track SET status = 'removed' WHERE status = 'queued'").execute(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::TestDb;

    fn t(n: u32) -> Track {
        Track { uri: format!("demo:track:{:02}", n), title: format!("Song {}", n), artist: "Band".into(),
                album: "Album".into(), image_url: None, duration_ms: 1000 * n, link: None }
    }

    fn order(c: &mut SqliteConnection) -> Vec<String> {
        queue(c, "").unwrap().into_iter().map(|e| e.title).collect()
    }

    #[test]
    fn requests_votes_and_order() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let a = request(c, "demo", &t(1), "Anna", 3).unwrap();
        let b = request(c, "demo", &t(2), "Ben", 3).unwrap();
        let _ = request(c, "demo", &t(3), "Cem", 3).unwrap();
        assert_eq!(a, Requested { id: a.id, duplicate: false });
        // equal votes: who asked first
        assert_eq!(order(c), ["Song 1", "Song 2", "Song 3"]);

        // votes move a song up; one per nickname (case does not matter)
        assert!(vote(c, b.id, "Dora").unwrap());
        assert!(!vote(c, b.id, "dora").unwrap());
        assert_eq!(order(c), ["Song 2", "Song 1", "Song 3"]);
        let q = queue(c, "DORA").unwrap();
        assert_eq!((q[0].votes, q[0].voted, q[1].voted), (2, true, false));

        // requesting a queued song again is a vote, not a second entry
        let again = request(c, "demo", &t(3), "Emil", 3).unwrap();
        assert!(again.duplicate);
        let again = request(c, "demo", &t(3), "Finn", 3).unwrap();
        assert!(again.duplicate);
        assert_eq!(order(c), ["Song 3", "Song 2", "Song 1"]);

        assert!(unvote(c, b.id, "Dora").unwrap());
        assert!(!unvote(c, b.id, "Dora").unwrap());
        assert_eq!(vote(c, 999, "Dora"), Err(StoreError::NotFound));
    }

    #[test]
    fn open_requests_per_nick_are_limited() {
        let db = TestDb::new();
        let c = &mut db.conn();
        request(c, "demo", &t(1), "Anna", 2).unwrap();
        request(c, "demo", &t(2), "anna", 2).unwrap();
        assert_eq!(request(c, "demo", &t(3), "ANNA", 2), Err(StoreError::TooManyOpen(2)));
        // a duplicate is only a vote and always allowed
        assert!(request(c, "demo", &t(1), "Anna", 2).unwrap().duplicate);
        // once one is played, there is room again
        let first = next(c).unwrap().unwrap();
        start(c, first.id).unwrap();
        request(c, "demo", &t(3), "Anna", 2).unwrap();
        // 0 = no limit
        for n in 4..10 { request(c, "demo", &t(n), "Ben", 0).unwrap(); }
    }

    #[test]
    fn playing_played_history_and_admin() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let a = request(c, "demo", &t(1), "Anna", 0).unwrap();
        let b = request(c, "demo", &t(2), "Ben", 0).unwrap();
        let x = request(c, "demo", &t(3), "Cem", 0).unwrap();

        start(c, a.id).unwrap();
        assert_eq!(playing(c, "").unwrap().unwrap().id, a.id);
        assert_eq!(order(c), ["Song 2", "Song 3"]);
        // a playing song cannot be requested again, it counts as a vote
        assert!(request(c, "demo", &t(1), "Ben", 0).unwrap().duplicate);
        // votes for queued and playing songs, not for played ones
        assert!(vote(c, a.id, "Cem").unwrap());

        start(c, b.id).unwrap(); // the previous one counts as played
        finish(c, b.id).unwrap();
        assert!(playing(c, "").unwrap().is_none());
        let h: Vec<i32> = history(c, 10).unwrap().iter().map(|e| e.id).collect();
        assert_eq!(h, [a.id, b.id]);
        assert_eq!(history(c, 1).unwrap()[0].id, b.id, "limit keeps the newest");
        // played songs may be requested again
        assert!(!request(c, "demo", &t(1), "Dora", 0).unwrap().duplicate);

        remove(c, x.id).unwrap();
        assert_eq!(remove(c, x.id), Err(StoreError::NotFound));
        assert_eq!(clear(c).unwrap(), 1);
        assert!(queue(c, "").unwrap().is_empty());
        assert!(next(c).unwrap().is_none());
    }

    #[test]
    fn songs_are_voted_out() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let a = request(c, "demo", &t(1), "Anna", 0).unwrap().id;
        let b = request(c, "demo", &t(2), "Ben", 0).unwrap().id;
        // a downvote replaces the vote of the same nickname, and the order follows up - down
        assert_eq!(downvote(c, a, "Anna", 3).unwrap(), Downvoted { downvotes: 1, removed: false });
        let q = queue(c, "anna").unwrap();
        assert_eq!(q.iter().map(|e| e.id).collect::<Vec<_>>(), [b, a]);
        assert_eq!((q[1].votes, q[1].downvotes, q[1].voted, q[1].downvoted), (0, 1, false, true));
        assert_eq!(downvote(c, a, "Anna", 3).unwrap().downvotes, 1, "once per nickname");
        downvote(c, a, "Cem", 3).unwrap();
        assert_eq!(downvote(c, a, "Dora", 3).unwrap(), Downvoted { downvotes: 3, removed: true });
        assert_eq!(queue(c, "").unwrap().len(), 1);
        assert_eq!(downvote(c, a, "Emil", 3), Err(StoreError::NotFound), "gone");

        // playing songs collect downvotes, the engine decides; threshold 0 = never removed
        start(c, b).unwrap();
        assert_eq!(downvote(c, b, "Anna", 1).unwrap(), Downvoted { downvotes: 1, removed: false });
        assert_eq!(downvotes(c, b).unwrap(), 1);
        let x = request(c, "demo", &t(3), "Cem", 0).unwrap().id;
        for n in ["A", "B", "C", "D"] { assert!(!downvote(c, x, n, 0).unwrap().removed); }
        // voting for it again takes the downvote back
        assert!(vote(c, x, "A").unwrap());
        assert_eq!(downvotes(c, x).unwrap(), 3);
        assert!(unvote(c, x, "B").unwrap());
        assert_eq!(downvotes(c, x).unwrap(), 2);
    }

    #[test]
    fn texts_from_the_service_are_clipped() {
        let db = TestDb::new();
        let c = &mut db.conn();
        let mut long = t(1);
        long.title = format!("{}\u{7}", "x".repeat(300));
        request(c, "demo", &long, "Anna", 0).unwrap();
        assert_eq!(queue(c, "").unwrap()[0].title.len(), 200);
    }
}
