-- Pairs compared and found not to be the same picture, `a` < `b`: the daily search compares
-- only what is new. `version` is that of the comparison; an older one is compared again.
CREATE TABLE duplicate_rejections (
    a       TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    b       TEXT NOT NULL REFERENCES assets (id) ON DELETE CASCADE,
    version INTEGER NOT NULL,
    PRIMARY KEY (a, b)
) STRICT, WITHOUT ROWID;
CREATE INDEX duplicate_rejections_by_b ON duplicate_rejections (b);

-- 1: the daily search (or `halden duplicates scan`) still has to look for this photo's copies.
ALTER TABLE assets ADD COLUMN scan_due INTEGER NOT NULL DEFAULT 0;
CREATE INDEX assets_scan_due ON assets (created_at) WHERE scan_due = 1;
