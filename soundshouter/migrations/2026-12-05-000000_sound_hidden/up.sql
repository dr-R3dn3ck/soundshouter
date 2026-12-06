-- Admins can withdraw a sound (hidden: not listed, not playable, file kept) and trim
-- it afterwards; the first trim keeps the original file, its path is in `original`.
ALTER TABLE sound ADD COLUMN hidden BOOLEAN NOT NULL DEFAULT 0;
ALTER TABLE sound ADD COLUMN original TEXT;
