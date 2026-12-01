-- Hidden photos: out of the library, the albums, the map and shared links; only the "Hidden"
-- view shows them. When it was hidden, or NULL.
ALTER TABLE assets ADD COLUMN hidden_at INTEGER;
CREATE INDEX assets_hidden ON assets (user_id, hidden_at) WHERE hidden_at IS NOT NULL;

-- Folders for albums, inside each other (Trips › 2026 › Italy). Like albums they sync by `seq`
-- and leave a tombstone when deleted.
CREATE TABLE album_folders (
    id         TEXT PRIMARY KEY NOT NULL,
    user_id    TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name       TEXT NOT NULL,
    -- The folder it is in, or NULL at the top.
    parent_id  TEXT,
    sort_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    seq        INTEGER NOT NULL,
    deleted_at INTEGER
);
CREATE INDEX album_folders_by_user_seq ON album_folders (user_id, seq);

-- The folder an album is in, or NULL at the top.
ALTER TABLE albums ADD COLUMN folder_id TEXT;
