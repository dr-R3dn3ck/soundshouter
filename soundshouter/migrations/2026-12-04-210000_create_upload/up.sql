-- Uploads waiting for approval by an admin. They are not sounds yet: the file sits
-- in the uploads folder, category and subcategory are only names. On approval the
-- category/subcategory are created, the file moves to the sound folder and a sound
-- row is inserted; on rejection row and file are deleted.
CREATE TABLE upload
(
    id          INTEGER      not null
        primary key,
    name        VARCHAR(50)  not null,
    category    VARCHAR(50)  not null,
    subcategory VARCHAR(50),
    file        VARCHAR(100) not null
        unique,
    duration    FLOAT        not null,
    size        INTEGER      not null,
    created_at  TEXT         not null default CURRENT_TIMESTAMP
);
