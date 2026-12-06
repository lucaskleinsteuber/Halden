-- Search in plain words. A photo's vector says what it shows, in the numbers of a search model;
-- the text read in it (receipts, signs, screenshots) is searched word by word. Both stay on the
-- server, per account, and go when the photo is deleted for good.
CREATE TABLE asset_vectors (
    -- A row number that only grows: the server keeps the vectors in memory and reads only
    -- newer rows (a vector made again gets a new number).
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    asset_id  TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    user_id   TEXT NOT NULL,
    model     TEXT NOT NULL,
    -- 'photo' for the whole picture (others may follow, e.g. the photo inside a screenshot).
    kind      TEXT NOT NULL DEFAULT 'photo',
    -- Little-endian f32, length 1.
    embedding BLOB NOT NULL,
    UNIQUE (asset_id, model, kind)
) STRICT;
CREATE INDEX asset_vectors_by_user ON asset_vectors (user_id, model, id);

CREATE TABLE asset_text (
    id         INTEGER PRIMARY KEY,
    asset_id   TEXT NOT NULL UNIQUE REFERENCES assets (id) ON DELETE CASCADE,
    user_id    TEXT NOT NULL,
    model      TEXT NOT NULL,
    -- The lines, one per line, in reading order.
    text       TEXT NOT NULL,
    -- Each line with how sure the reader was and where it is (fractions of the photo).
    lines_json TEXT NOT NULL
) STRICT;
CREATE INDEX asset_text_by_user ON asset_text (user_id);

-- Trigrams find a word inside a longer one ("rechnung" in "Stromrechnung"); case and accents
-- don't matter ("koln" finds "Köln").
CREATE VIRTUAL TABLE asset_text_index USING fts5 (
    text,
    content = 'asset_text',
    content_rowid = 'id',
    tokenize = 'trigram remove_diacritics 1'
);
CREATE TRIGGER asset_text_added AFTER INSERT ON asset_text BEGIN
    INSERT INTO asset_text_index (rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER asset_text_removed AFTER DELETE ON asset_text BEGIN
    INSERT INTO asset_text_index (asset_text_index, rowid, text) VALUES ('delete', old.id, old.text);
END;
CREATE TRIGGER asset_text_changed AFTER UPDATE ON asset_text BEGIN
    INSERT INTO asset_text_index (asset_text_index, rowid, text) VALUES ('delete', old.id, old.text);
    INSERT INTO asset_text_index (rowid, text) VALUES (new.id, new.text);
END;

-- Which model made the photo's vector and read its text (NULL: not yet; "<model>:unreadable"
-- when the photo could not be read).
ALTER TABLE assets ADD COLUMN search_model TEXT;
ALTER TABLE assets ADD COLUMN text_model TEXT;
CREATE INDEX assets_search_waiting ON assets (created_at) WHERE search_model IS NULL;
CREATE INDEX assets_text_waiting ON assets (created_at) WHERE text_model IS NULL;
