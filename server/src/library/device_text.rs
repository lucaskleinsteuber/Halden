//! Text the owner's devices read in their photos (the iPhone, with Apple's own reader): which
//! photos still wait for it, and keeping what comes back. Such a result replaces one the server
//! read itself, and the server never reads that photo again.

use sqlx::Row;

use crate::{ai::ocr::Line, db::Db};

/// `assets.text_model` of a photo read by a device starts with this.
pub const PREFIX: &str = "device:";

/// Lines kept for one photo at most.
pub const MOST_LINES: usize = 400;
/// Letters of one line at most.
pub const MOST_LETTERS: usize = 500;

/// Photos and videos no device has read yet (newest first, at most `limit`), and how many there
/// are in all.
pub async fn waiting(
    db: &Db,
    user_id: &str,
    limit: i64,
) -> Result<(Vec<String>, i64), sqlx::Error> {
    const WAITING: &str = "FROM assets a WHERE a.user_id = ?1 AND a.deleted_at IS NULL \
         AND a.trashed_at IS NULL AND a.kind IN ('photo', 'video') \
         AND (a.text_model IS NULL OR a.text_model NOT LIKE 'device:%') \
         AND EXISTS (SELECT 1 FROM asset_files f WHERE f.asset_id = a.id AND f.role = 'preview')";
    let ids = sqlx::query(sqlx::AssertSqlSafe(format!(
        "SELECT a.id {WAITING} ORDER BY a.taken_at DESC, a.id LIMIT ?2"
    )))
    .bind(user_id)
    .bind(limit)
    .fetch_all(db.read())
    .await?
    .into_iter()
    .map(|row| row.get(0))
    .collect();
    let (remaining,): (i64,) =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("SELECT count(*) {WAITING}")))
            .bind(user_id)
            .fetch_one(db.read())
            .await?;
    Ok((ids, remaining))
}

/// Keeps what a device read. `false`: the account has no such photo.
pub async fn store(
    db: &Db,
    user_id: &str,
    asset_id: &str,
    reader: &str,
    lines: &[Line],
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let done = sqlx::query(
        "UPDATE assets SET text_model = ? WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(format!("{PREFIX}{reader}"))
    .bind(asset_id)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    if done.rows_affected() == 0 {
        return Ok(false);
    }
    if lines.is_empty() {
        sqlx::query("DELETE FROM asset_text WHERE asset_id = ?")
            .bind(asset_id)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO asset_text (asset_id, user_id, model, text, lines_json) \
             VALUES (?, ?, ?, ?, ?) \
             ON CONFLICT (asset_id) DO UPDATE SET model = excluded.model, \
                 text = excluded.text, lines_json = excluded.lines_json",
        )
        .bind(asset_id)
        .bind(user_id)
        .bind(format!("{PREFIX}{reader}"))
        .bind(crate::ai::ocr::text_of(lines))
        .bind(serde_json::to_string(lines).unwrap_or_else(|_| "[]".into()))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(true)
}
