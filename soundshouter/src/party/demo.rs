//! Demo provider: a made-up catalog and a simulated player, nothing is played.
//! To try the party mode without a music service (`provider = "demo"`), and used by
//! the tests of the engine and the API.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::{MusicProvider, Playback, ProviderError, ProviderStatus, SearchPage, Track};

/// Made-up songs (artist, title, seconds). Short, so the demo moves along.
const CATALOG: [(&str, &str, u32); 24] = [
    ("Die Lötkolben", "Ping 1337", 64), ("Die Lötkolben", "Kabelsalat", 71), ("Die Lötkolben", "Lagspike", 58),
    ("Neon Papier", "Magenta Nacht", 83), ("Neon Papier", "Cyan Morgen", 77), ("Neon Papier", "Rasterfahndung", 69),
    ("LAN-Kommando", "Frag mich nicht", 62), ("LAN-Kommando", "Respawn", 55), ("LAN-Kommando", "Headshot Haiku", 49),
    ("Mega Lässig", "Bass im Keller", 90), ("Mega Lässig", "Mate statt Schlaf", 74), ("Mega Lässig", "Shout it out", 66),
    ("Pixelpiraten", "8 Bit Seemann", 59), ("Pixelpiraten", "Hiscore Hafen", 81), ("Pixelpiraten", "Kompass kaputt", 63),
    ("Die Router", "Paketverlust", 72), ("Die Router", "TTL 1", 52), ("Die Router", "Switch dich frei", 68),
    ("Kellerkinder", "Taschenlampe", 61), ("Kellerkinder", "Treppe runter", 57), ("Kellerkinder", "Gummistiefel", 76),
    ("Synthie Sven", "Röhrenmonitor", 88), ("Synthie Sven", "Diskettenlaufwerk", 79), ("Synthie Sven", "Modem-Liebe", 70),
];

const PAGE: usize = 10;

pub fn catalog() -> Vec<Track> {
    CATALOG.iter().enumerate().map(|(i, (artist, title, secs))| Track {
        uri: format!("demo:track:{:02}", i + 1),
        title: title.to_string(),
        artist: artist.to_string(),
        album: format!("{} Live", artist),
        image_url: None,
        duration_ms: secs * 1000,
        link: None,
    }).collect()
}

fn slug(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect()
}

fn artist_of(name: &str) -> super::Artist {
    super::Artist { uri: format!("demo:artist:{}", slug(name)), name: name.to_string(), image_url: None }
}

fn album_of(artist: &str) -> super::Album {
    super::Album { uri: format!("demo:album:{}", slug(artist)), name: format!("{} Live", artist), artist: artist.to_string(),
                   image_url: None, year: Some("2026".into()) }
}

#[derive(Debug)]
struct State {
    track: Option<Track>,
    /// position when the song was (re)started or paused
    offset: Duration,
    since: Option<Instant>,
    volume: u8,
}

/// Simulated player. `speed` > 1 makes songs end sooner (tests).
pub struct Demo {
    state: Mutex<State>,
    speed: u32,
    /// every call, for tests: "play demo:track:01", "volume 35", ...
    pub calls: Mutex<Vec<String>>,
}

impl Default for Demo {
    fn default() -> Self { Demo::with_speed(1) }
}

impl Demo {
    pub fn with_speed(speed: u32) -> Self {
        Demo { state: Mutex::new(State { track: None, offset: Duration::ZERO, since: None, volume: 80 }),
               speed: speed.max(1), calls: Mutex::new(Vec::new()) }
    }

    fn log(&self, s: String) { self.calls.lock().unwrap().push(s); }

    fn position(&self, st: &State) -> Duration {
        st.offset + st.since.map(|s| s.elapsed() * self.speed).unwrap_or_default()
    }

    /// Jumps to a position in the current song (tests).
    #[cfg(test)]
    pub fn seek(&self, ms: u32) {
        let mut st = self.state.lock().unwrap();
        st.offset = Duration::from_millis(ms as u64);
        if st.since.is_some() { st.since = Some(Instant::now()); }
    }

    /// Lets the current song end right away (tests).
    pub fn finish_song(&self) {
        let mut st = self.state.lock().unwrap();
        if let Some(t) = &st.track {
            st.offset = Duration::from_millis(t.duration_ms as u64);
            st.since = None;
        }
    }
}

#[rocket::async_trait]
impl MusicProvider for Demo {
    fn id(&self) -> &'static str { "demo" }
    fn label(&self) -> &'static str { "Demo (ohne Musikdienst)" }
    fn accepts(&self, uri: &str) -> bool { uri.starts_with("demo:track:") }

    async fn status(&self) -> ProviderStatus {
        ProviderStatus { connected: true, ready: true, search: true,
                         message: Some("Demo-Modus: Es wird keine Musik abgespielt.".into()) }
    }

    async fn search(&self, query: &str, offset: u32) -> Result<SearchPage, ProviderError> {
        let q = query.to_lowercase();
        let hits: Vec<Track> = catalog().into_iter()
            .filter(|t| q.split_whitespace().all(|w| t.title.to_lowercase().contains(w) || t.artist.to_lowercase().contains(w)))
            .collect();
        let start = (offset as usize).min(hits.len());
        let items: Vec<Track> = hits[start..].iter().take(PAGE).cloned().collect();
        let next = (start + PAGE < hits.len()).then_some((start + PAGE) as u32);
        // artists and albums of the matching songs (first page only)
        let (mut artists, mut albums): (Vec<super::Artist>, Vec<super::Album>) = (vec![], vec![]);
        if offset == 0 && !q.trim().is_empty() {
            for t in &hits {
                let a = artist_of(&t.artist);
                if !artists.contains(&a) { artists.push(a); }
                let al = album_of(&t.artist);
                if !albums.contains(&al) { albums.push(al); }
            }
        }
        Ok(SearchPage { items, offset, next, artists, albums })
    }

    async fn track(&self, uri: &str) -> Result<Track, ProviderError> {
        catalog().into_iter().find(|t| t.uri == uri).ok_or(ProviderError::NotFound)
    }

    async fn album(&self, uri: &str) -> Result<super::AlbumPage, ProviderError> {
        let tracks: Vec<Track> = catalog().into_iter().filter(|t| album_of(&t.artist).uri == uri).collect();
        let first = tracks.first().ok_or(ProviderError::NotFound)?;
        Ok(super::AlbumPage { album: album_of(&first.artist), tracks })
    }

    async fn artist(&self, uri: &str) -> Result<super::ArtistPage, ProviderError> {
        let tracks: Vec<Track> = catalog().into_iter().filter(|t| artist_of(&t.artist).uri == uri).collect();
        let first = tracks.first().ok_or(ProviderError::NotFound)?;
        Ok(super::ArtistPage { artist: artist_of(&first.artist), albums: vec![album_of(&first.artist)], tracks })
    }

    async fn playback(&self) -> Result<Option<Playback>, ProviderError> {
        let mut st = self.state.lock().unwrap();
        let Some(track) = st.track.clone() else { return Ok(None) };
        let len = Duration::from_millis(track.duration_ms as u64);
        let mut pos = self.position(&st);
        if pos >= len {
            // like Spotify after a single song: stopped at the end
            st.offset = len;
            st.since = None;
            pos = len;
        }
        Ok(Some(Playback { track, position_ms: pos.as_millis() as u32, playing: st.since.is_some(), volume: Some(st.volume) }))
    }

    async fn play(&self, uri: &str) -> Result<(), ProviderError> {
        self.log(format!("play {}", uri));
        let track = catalog().into_iter().find(|t| t.uri == uri)
            // a playlist (fallback): plays its first song
            .or_else(|| uri.starts_with("demo:playlist:").then(|| catalog()[0].clone()))
            .ok_or(ProviderError::NotFound)?;
        let mut st = self.state.lock().unwrap();
        st.track = Some(track);
        st.offset = Duration::ZERO;
        st.since = Some(Instant::now());
        Ok(())
    }

    async fn pause(&self) -> Result<(), ProviderError> {
        self.log("pause".into());
        let mut st = self.state.lock().unwrap();
        if st.since.is_some() {
            st.offset = self.position(&st);
            st.since = None;
        }
        Ok(())
    }

    async fn resume(&self) -> Result<(), ProviderError> {
        self.log("resume".into());
        let mut st = self.state.lock().unwrap();
        if st.track.is_some() && st.since.is_none() { st.since = Some(Instant::now()); }
        Ok(())
    }

    async fn skip(&self) -> Result<(), ProviderError> {
        self.log("skip".into());
        self.finish_song();
        Ok(())
    }

    async fn playlists(&self, query: Option<&str>) -> Result<Vec<super::Playlist>, ProviderError> {
        let all = [("fuellmusik", "Füllmusik"), ("chill", "Chillout im Keller"), ("party", "LAN-Party Hits")];
        let q = query.unwrap_or("").to_lowercase();
        Ok(all.iter().filter(|(_, n)| n.to_lowercase().contains(&q)).map(|(id, n)| super::Playlist {
            uri: format!("demo:playlist:{}", id), name: n.to_string(), owner: Some("Demo".into()), tracks: Some(24), image_url: None, link: None,
        }).collect())
    }

    async fn playlist(&self, input: &str) -> Result<super::Playlist, ProviderError> {
        let uri = input.trim();
        let all = self.playlists(None).await?;
        all.into_iter().find(|p| p.uri == uri).ok_or(ProviderError::NotFound)
    }

    async fn set_volume(&self, percent: u8) -> Result<(), ProviderError> {
        self.log(format!("volume {}", percent));
        self.state.lock().unwrap().volume = percent.min(100);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[rocket::async_test]
    async fn search_pages_and_playback() {
        let d = Demo::default();
        let all = d.search("", 0).await.unwrap();
        assert_eq!((all.items.len(), all.next), (10, Some(10)));
        assert_eq!(d.search("", 20).await.unwrap().next, None);
        let hits = d.search("lötkolben ping", 0).await.unwrap();
        assert_eq!(hits.items.len(), 1);
        assert_eq!(hits.items[0].title, "Ping 1337");
        assert_eq!(hits.artists[0].name, "Die Lötkolben");
        assert!(all.artists.is_empty(), "empty search: only songs");

        let artist = d.artist(&hits.artists[0].uri).await.unwrap();
        assert_eq!((artist.tracks.len(), artist.albums[0].name.as_str()), (3, "Die Lötkolben Live"));
        let album = d.album(&hits.albums[0].uri).await.unwrap();
        assert_eq!(album.tracks.len(), 3);
        assert_eq!(d.album("demo:album:nix").await, Err(ProviderError::NotFound));

        assert_eq!(d.playback().await.unwrap(), None);
        d.play("demo:track:01").await.unwrap();
        let p = d.playback().await.unwrap().unwrap();
        assert!(p.playing);
        d.pause().await.unwrap();
        assert!(!d.playback().await.unwrap().unwrap().playing);
        d.resume().await.unwrap();
        d.finish_song();
        let p = d.playback().await.unwrap().unwrap();
        assert_eq!((p.playing, p.position_ms), (false, 64_000));
        assert_eq!(d.play("spotify:track:x").await, Err(ProviderError::NotFound));
    }
}
