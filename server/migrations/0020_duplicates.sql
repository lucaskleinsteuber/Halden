-- Finding the same picture twice: a smaller copy from a messenger, a screenshot of it, a copy cut
-- a little at the edges. Found by how the photos look, never by their dates or other data. All of
-- it per account, and gone when a photo is deleted for good.

-- How a photo looks, worked out from its preview.
CREATE TABLE asset_looks (
    asset_id       TEXT PRIMARY KEY NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    user_id        TEXT NOT NULL,
    -- The part that is the picture, in fractions of the whole: without plain borders, or the
    -- photo shown in a screenshot.
    rect_x         REAL NOT NULL,
    rect_y         REAL NOT NULL,
    rect_width     REAL NOT NULL,
    rect_height    REAL NOT NULL,
    -- 1: the part is a photo found inside a screenshot.
    region         INTEGER NOT NULL,
    -- Fingerprints of the part (64 bits each).
    phash          INTEGER NOT NULL,
    dhash          INTEGER NOT NULL,
    -- How sharp the photo is (variance of the Laplacian at 512 pixels), and per cell of a
    -- 16 × 16 grid (one byte each), so sharpness in a face can be told.
    sharpness      REAL NOT NULL,
    sharpness_grid BLOB NOT NULL,
    -- Shares of nearly black and nearly white pixels.
    dark           REAL NOT NULL,
    bright         REAL NOT NULL
) STRICT;
CREATE INDEX asset_looks_by_user ON asset_looks (user_id);

-- Two photos that show the same picture, `a` < `b`. Where a lies on b: a point at fractions
-- (x, y) of a is at (sx·x + tx, sy·y + ty) in fractions of b.
CREATE TABLE duplicate_pairs (
    a        TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    b        TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    user_id  TEXT NOT NULL,
    -- How alike they are, lined up (correlation, 1: the same).
    score    REAL NOT NULL,
    sx       REAL NOT NULL,
    sy       REAL NOT NULL,
    tx       REAL NOT NULL,
    ty       REAL NOT NULL,
    found_at INTEGER NOT NULL,
    PRIMARY KEY (a, b)
) STRICT, WITHOUT ROWID;
CREATE INDEX duplicate_pairs_by_user ON duplicate_pairs (user_id);
CREATE INDEX duplicate_pairs_by_b ON duplicate_pairs (b);

-- Photos the owner said are not duplicates, or not one series: never offered together again.
CREATE TABLE duplicate_dismissals (
    a       TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    b       TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    user_id TEXT NOT NULL,
    kind    TEXT NOT NULL CHECK (kind IN ('duplicate', 'similar')),
    at      INTEGER NOT NULL,
    PRIMARY KEY (a, b, kind)
) STRICT, WITHOUT ROWID;
CREATE INDEX duplicate_dismissals_by_user ON duplicate_dismissals (user_id);
CREATE INDEX duplicate_dismissals_by_b ON duplicate_dismissals (b);

-- With which look (its version) and search model the photo was checked for duplicates
-- ("1:siglip2-b32", "1:" without a search model; NULL: not yet).
ALTER TABLE assets ADD COLUMN look_key TEXT;
CREATE INDEX assets_look_waiting ON assets (created_at) WHERE look_key IS NULL AND kind = 'photo';
-- On a copy merged into another photo: the photo kept (the copy sits in the trash).
ALTER TABLE assets ADD COLUMN merged_into TEXT;
