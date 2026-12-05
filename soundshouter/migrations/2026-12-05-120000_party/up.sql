-- Party mode: songs requested by the guests (by nickname) and their votes. The music
-- service plays them; soundshouter keeps the queue. status: queued, playing, played
-- or removed (by an admin). Played songs stay for the history / playlist export.
CREATE TABLE party_track
(
    id           INTEGER      not null primary key,
    provider     VARCHAR(20)  not null,
    uri          VARCHAR(200) not null,
    title        VARCHAR(200) not null,
    artist       VARCHAR(200) not null,
    album        VARCHAR(200) not null default '',
    image_url    VARCHAR(500),
    duration_ms  INTEGER      not null default 0,
    link         VARCHAR(500),
    requested_by VARCHAR(20)  not null,
    requested_at TEXT         not null default CURRENT_TIMESTAMP,
    status       VARCHAR(10)  not null default 'queued',
    played_at    TEXT
);
CREATE INDEX party_track_status ON party_track (status);

-- one vote per nickname and song; the guest who requested a song has voted for it
CREATE TABLE party_vote
(
    track_id INTEGER     not null,
    nick     VARCHAR(20) not null collate nocase,
    primary key (track_id, nick)
);

-- credentials of the music services (API keys, OAuth tokens), encrypted with the key
-- from the party key file; never passwords
CREATE TABLE party_secret
(
    name       VARCHAR(50) not null primary key,
    value      TEXT        not null,
    updated_at TEXT        not null default CURRENT_TIMESTAMP
);
