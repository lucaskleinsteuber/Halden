-- Favourites: when the photo got its heart, or NULL. Synced like every other correction, and
-- kept in step with Apple Photos' favourites by the iPhone app.
ALTER TABLE assets ADD COLUMN favorite_at INTEGER;
CREATE INDEX assets_favorite ON assets (user_id, favorite_at) WHERE favorite_at IS NOT NULL;
