-- Leaderboard: one row per nickname (there are no accounts; the web app sends the
-- nickname it is using). Shouts are counted by POST /play, game points come from the
-- games in the web app (best run and total per game).
CREATE TABLE player
(
    id            INTEGER     not null
        primary key,
    nick          VARCHAR(20) not null
        unique collate nocase,
    shouts        INTEGER     not null default 0,
    jumprun_best  INTEGER     not null default 0,
    jumprun_total INTEGER     not null default 0,
    keller_best   INTEGER     not null default 0,
    keller_total  INTEGER     not null default 0,
    updated_at    TEXT        not null default CURRENT_TIMESTAMP
);

-- who uploaded a sound (the nickname of the web app), shown to the admin
ALTER TABLE upload ADD COLUMN uploader VARCHAR(20);
