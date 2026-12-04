-- "Meine Uploads" in the web app: every upload gets a random token that only the
-- uploading browser knows; with it the browser asks for the status. Approved and
-- rejected uploads stay as small rows (the file of a rejected upload is deleted).
ALTER TABLE upload ADD COLUMN token VARCHAR(64);
ALTER TABLE upload ADD COLUMN status VARCHAR(10) NOT NULL DEFAULT 'pending';
ALTER TABLE upload ADD COLUMN sound_id INTEGER;
ALTER TABLE upload ADD COLUMN decided_at TEXT;
CREATE UNIQUE INDEX upload_token ON upload (token);
