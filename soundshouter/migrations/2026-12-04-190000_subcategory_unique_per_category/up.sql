-- subcategory names were unique across all categories (name UNIQUE), so e.g.
-- Movies/Classics and Music/Classics could not both exist. Make them unique per
-- category only. SQLite cannot drop a constraint, so the table is rebuilt;
-- ids are kept, so sound.subcategory_id stays valid.
CREATE TABLE subcategory_new
(
    id          INTEGER     not null
        primary key,
    category_id INTEGER     not null
        references category,
    name        VARCHAR(50) not null,
    unique (category_id, name)
);

INSERT INTO subcategory_new (id, category_id, name)
SELECT id, category_id, name FROM subcategory;

DROP TABLE subcategory;

ALTER TABLE subcategory_new RENAME TO subcategory;
