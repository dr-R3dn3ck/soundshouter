DROP INDEX upload_token;
ALTER TABLE upload DROP COLUMN decided_at;
ALTER TABLE upload DROP COLUMN sound_id;
ALTER TABLE upload DROP COLUMN status;
ALTER TABLE upload DROP COLUMN token;
