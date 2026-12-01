-- People found in the photos, and the faces that belong to them. A face's description (128
-- numbers) stays on the server; devices get the people and where their faces are.
CREATE TABLE people (
    id            TEXT PRIMARY KEY NOT NULL,
    user_id       TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name          TEXT,
    -- Left out of the People view (not deleted: new photos of them still find them).
    hidden        INTEGER NOT NULL DEFAULT 0,
    -- The face shown for them; NULL: their best one.
    cover_face_id TEXT,
    created_at    INTEGER NOT NULL,
    updated_at    INTEGER NOT NULL
) STRICT;
CREATE INDEX people_by_user ON people (user_id);

CREATE TABLE faces (
    id              TEXT PRIMARY KEY NOT NULL,
    asset_id        TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    user_id         TEXT NOT NULL,
    person_id       TEXT,
    -- Where in the photo, as fractions of its width and height.
    x               REAL NOT NULL,
    y               REAL NOT NULL,
    width           REAL NOT NULL,
    height          REAL NOT NULL,
    score           REAL NOT NULL,
    -- 128 little-endian f32, length 1; NULL for a face marked by hand.
    embedding       BLOB,
    -- Set by hand: the automatic grouping never moves it.
    manual          INTEGER NOT NULL DEFAULT 0,
    -- "This is not X": never given to that person again.
    not_person_id   TEXT,
    created_at      INTEGER NOT NULL
) STRICT;
CREATE INDEX faces_by_asset ON faces (asset_id);
CREATE INDEX faces_by_person ON faces (person_id);
CREATE INDEX faces_by_user ON faces (user_id);

-- Which face model looked at the photo (NULL: not yet).
ALTER TABLE assets ADD COLUMN faces_model TEXT;
CREATE INDEX assets_faces_waiting ON assets (user_id) WHERE faces_model IS NULL AND kind = 'photo';
