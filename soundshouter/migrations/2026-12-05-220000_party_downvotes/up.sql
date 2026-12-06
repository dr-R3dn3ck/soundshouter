-- +1 = vote for a song, -1 = vote it out
ALTER TABLE party_vote ADD COLUMN value INTEGER NOT NULL DEFAULT 1;
