-- Versions of a photo made by editing with a model (cut out, erased, edited by text). The
-- original never changes; a version is a file of its own on the fast disk, named by its hash.
CREATE TABLE asset_versions (
    id         TEXT PRIMARY KEY NOT NULL,
    asset_id   TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    user_id    TEXT NOT NULL,
    kind       TEXT NOT NULL CHECK (kind IN ('background', 'erase', 'prompt')),
    -- What was asked for (editing by text), or NULL.
    prompt     TEXT,
    -- The model that made it, by id.
    model      TEXT NOT NULL,
    sha256     BLOB NOT NULL,
    size       INTEGER NOT NULL,
    mime       TEXT NOT NULL,
    path       TEXT NOT NULL,
    width      INTEGER,
    height     INTEGER,
    created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX asset_versions_by_asset ON asset_versions (asset_id);
CREATE INDEX asset_versions_by_hash ON asset_versions (user_id, sha256);

-- The version shown instead of the original (NULL: the original), and the versions as the
-- asset object carries them (kept in step with the table, so a sync reads one row per asset).
ALTER TABLE assets ADD COLUMN version_id TEXT;
ALTER TABLE assets ADD COLUMN versions_json TEXT;

-- Editing with a model, waiting or running in the background.
CREATE TABLE ai_tasks (
    id          TEXT PRIMARY KEY NOT NULL,
    user_id     TEXT NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    asset_id    TEXT NOT NULL,
    task        TEXT NOT NULL CHECK (task IN ('background', 'erase', 'prompt')),
    params_json TEXT NOT NULL,
    state       TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'failed', 'cancelled')),
    progress    REAL NOT NULL DEFAULT 0,
    error       TEXT,
    version_id  TEXT,
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
) STRICT;
CREATE INDEX ai_tasks_waiting ON ai_tasks (state, created_at);
CREATE INDEX ai_tasks_by_user ON ai_tasks (user_id, created_at);
