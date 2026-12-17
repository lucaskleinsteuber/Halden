-- Marked points of each picture (to find parts cut out of it) and whether a pair's one picture
-- is such a part.
ALTER TABLE asset_looks ADD COLUMN points BLOB NOT NULL DEFAULT x'';
ALTER TABLE duplicate_pairs ADD COLUMN cropped INTEGER NOT NULL DEFAULT 0;
