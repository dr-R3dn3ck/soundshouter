-- fails if the same subcategory name exists in several categories
CREATE TABLE subcategory_old
(
    id          INTEGER     not null
        primary key,
    category_id INTEGER     not null
        references category,
    name        VARCHAR(50) not null
        unique,
    unique (category_id, name)
);

INSERT INTO subcategory_old (id, category_id, name)
SELECT id, category_id, name FROM subcategory;

DROP TABLE subcategory;

ALTER TABLE subcategory_old RENAME TO subcategory;
