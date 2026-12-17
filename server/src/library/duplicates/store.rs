//! Looks and duplicate pairs in the database.

use sqlx::{Row, SqliteConnection};

use super::{
    look::{self, Look, Rect},
    matching::{self, Map},
    points::{self, Point},
};
use crate::db::{Db, now_ms};

/// Keeps how a photo looks (replacing an older look).
pub async fn save_look(
    conn: &mut SqliteConnection,
    user_id: &str,
    asset_id: &str,
    look: &Look,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO asset_looks (asset_id, user_id, rect_x, rect_y, rect_width, rect_height, \
             region, phash, dhash, sharpness, sharpness_grid, dark, bright, points) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) \
         ON CONFLICT (asset_id) DO UPDATE SET rect_x = excluded.rect_x, \
             rect_y = excluded.rect_y, rect_width = excluded.rect_width, \
             rect_height = excluded.rect_height, region = excluded.region, \
             phash = excluded.phash, dhash = excluded.dhash, sharpness = excluded.sharpness, \
             sharpness_grid = excluded.sharpness_grid, dark = excluded.dark, \
             bright = excluded.bright, points = excluded.points",
    )
    .bind(asset_id)
    .bind(user_id)
    .bind(look.rect.x)
    .bind(look.rect.y)
    .bind(look.rect.width)
    .bind(look.rect.height)
    .bind(look.region)
    .bind(look.phash as i64)
    .bind(look.dhash as i64)
    .bind(f64::from(look.sharpness))
    .bind(&look.sharpness_grid)
    .bind(f64::from(look.dark))
    .bind(f64::from(look.bright))
    .bind(points::to_blob(&look.points))
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// A photo that may be a duplicate of the one being checked, with what comparing needs.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub id: String,
    /// The part to compare, in fractions.
    pub rect: Rect,
    pub region: bool,
    pub screenshot: bool,
    pub burst: Option<String>,
    /// When its camera took it (`None`: no camera data, or only the upload's time).
    pub camera_time: Option<i64>,
    pub points: Vec<Point>,
}

/// Two files that both carry the time their camera took them, seconds apart, are two shots (a
/// series), never one picture twice: copies are found by their look, whatever their dates, but
/// a tripod series can look like copies of each other.
pub const SHOTS_APART_MS: i64 = 2000;

/// See `SHOTS_APART_MS`.
pub fn two_shots(a: Option<i64>, b: Option<i64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if (a - b).abs() >= SHOTS_APART_MS)
}

/// A screenshot: one the device said is, or a PNG shaped like a phone's screen.
pub fn is_screenshot(
    capture_mode: Option<&str>,
    mime: Option<&str>,
    width: Option<i64>,
    height: Option<i64>,
) -> bool {
    if capture_mode == Some("screenshot") {
        return true;
    }
    let (w, h) = (width.unwrap_or(0), height.unwrap_or(0));
    mime == Some("image/png") && w > 0 && h > 0 && w.max(h) as f64 / w.min(h) as f64 >= 1.6
}

/// Of these photos, the ones `asset_id` can be compared with: the account's, not deleted for
/// good, looked at, not already paired with it and not set apart from it.
pub async fn candidates(
    db: &Db,
    user_id: &str,
    asset_id: &str,
    ids: &[String],
) -> Result<Vec<Candidate>, sqlx::Error> {
    let ids_json = serde_json::to_string(ids).unwrap_or_else(|_| "[]".into());
    let rows = sqlx::query(
        "SELECT a.id, l.rect_x, l.rect_y, l.rect_width, l.rect_height, l.region, \
                a.capture_mode, f.mime, a.width, a.height, a.burst_id, \
                CASE WHEN (a.camera_make IS NOT NULL OR a.camera_model IS NOT NULL) \
                      AND a.taken_at_source != 'upload' THEN a.taken_at END, l.points \
         FROM assets a JOIN asset_looks l ON l.asset_id = a.id \
         LEFT JOIN asset_files f ON f.asset_id = a.id AND f.role = 'original' \
         WHERE a.user_id = ?1 AND a.id IN (SELECT value FROM json_each(?2)) AND a.id != ?3 \
           AND a.deleted_at IS NULL AND a.kind = 'photo' \
           AND NOT EXISTS (SELECT 1 FROM duplicate_pairs p \
                           WHERE (p.a = ?3 AND p.b = a.id) OR (p.a = a.id AND p.b = ?3)) \
           AND NOT EXISTS (SELECT 1 FROM duplicate_dismissals d WHERE d.kind = 'duplicate' \
                           AND ((d.a = ?3 AND d.b = a.id) OR (d.a = a.id AND d.b = ?3))) \
           AND NOT EXISTS (SELECT 1 FROM duplicate_rejections r WHERE r.version = ?4 \
                           AND r.a = min(?3, a.id) AND r.b = max(?3, a.id))",
    )
    .bind(user_id)
    .bind(ids_json)
    .bind(asset_id)
    .bind(comparison_version())
    .fetch_all(db.read())
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let region: bool = row.get(5);
            Candidate {
                id: row.get(0),
                rect: Rect {
                    x: row.get(1),
                    y: row.get(2),
                    width: row.get(3),
                    height: row.get(4),
                },
                region,
                screenshot: region
                    || is_screenshot(
                        row.get::<Option<String>, _>(6).as_deref(),
                        row.get::<Option<String>, _>(7).as_deref(),
                        row.get(8),
                        row.get(9),
                    ),
                burst: row.get(10),
                camera_time: row.get(11),
                points: points::from_blob(&row.get::<Vec<u8>, _>(12)),
            }
        })
        .collect())
}

/// What a rejection counts for: the comparison and the looks it compared.
fn comparison_version() -> i64 {
    matching::VERSION * 1000 + look::VERSION
}

/// Keeps that `x` and `y` were compared and are different pictures.
pub async fn add_rejection(db: &Db, x: &str, y: &str) -> Result<(), sqlx::Error> {
    let (a, b) = if x < y { (x, y) } else { (y, x) };
    sqlx::query(
        "INSERT INTO duplicate_rejections (a, b, version) \
         SELECT ?1, ?2, ?3 WHERE (SELECT count(*) FROM assets WHERE id IN (?1, ?2)) = 2 \
         ON CONFLICT (a, b) DO UPDATE SET version = excluded.version",
    )
    .bind(a)
    .bind(b)
    .bind(comparison_version())
    .execute(db.write())
    .await?;
    Ok(())
}

/// Has every photo looked for copies again (only pairs not compared before are compared).
/// Returns how many photos that is.
pub async fn request_scan(db: &Db) -> Result<u64, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE assets SET scan_due = 1 \
         WHERE kind = 'photo' AND deleted_at IS NULL AND look_key IS NOT NULL",
    )
    .execute(db.write())
    .await?;
    Ok(done.rows_affected())
}

const LAST_SCAN: &str = "duplicates_scanned_at";

/// Starts the daily search when its time `due_at` (ms) has passed since the last one.
pub async fn scan_if_due(db: &Db, due_at: i64) -> Result<Option<u64>, sqlx::Error> {
    let last: Option<(String,)> = sqlx::query_as("SELECT value FROM server_meta WHERE key = ?")
        .bind(LAST_SCAN)
        .fetch_optional(db.read())
        .await?;
    if last
        .and_then(|(v,)| v.parse::<i64>().ok())
        .is_some_and(|at| at >= due_at)
    {
        return Ok(None);
    }
    let photos = request_scan(db).await?;
    sqlx::query(
        "INSERT INTO server_meta (key, value) VALUES (?, ?) \
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(LAST_SCAN)
    .bind(now_ms().to_string())
    .execute(db.write())
    .await?;
    Ok(Some(photos))
}

/// Keeps that `x` and `y` show the same picture; `map` says where x lies on y.
pub async fn add_pair(
    db: &Db,
    user_id: &str,
    x: &str,
    y: &str,
    score: f32,
    map: Map,
    cropped: bool,
) -> Result<(), sqlx::Error> {
    let (a, b, map) = if x < y {
        (x, y, map)
    } else {
        (y, x, map.inverse())
    };
    sqlx::query(
        "INSERT INTO duplicate_pairs (a, b, user_id, score, sx, sy, tx, ty, found_at, cropped) \
         SELECT ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10 \
         WHERE (SELECT count(*) FROM assets WHERE id IN (?1, ?2) AND deleted_at IS NULL) = 2 \
         ON CONFLICT (a, b) DO UPDATE SET score = excluded.score, sx = excluded.sx, \
             sy = excluded.sy, tx = excluded.tx, ty = excluded.ty, cropped = excluded.cropped",
    )
    .bind(a)
    .bind(b)
    .bind(user_id)
    .bind(f64::from(score))
    .bind(map.sx)
    .bind(map.sy)
    .bind(map.tx)
    .bind(map.ty)
    .bind(now_ms())
    .bind(cropped)
    .execute(db.write())
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screenshots_are_told_by_mode_or_shape() {
        assert!(is_screenshot(
            Some("screenshot"),
            Some("image/jpeg"),
            None,
            None
        ));
        assert!(is_screenshot(
            None,
            Some("image/png"),
            Some(1179),
            Some(2556)
        ));
        assert!(!is_screenshot(
            None,
            Some("image/png"),
            Some(1600),
            Some(1200)
        ));
        assert!(!is_screenshot(
            None,
            Some("image/jpeg"),
            Some(1179),
            Some(2556)
        ));
    }

    #[test]
    fn camera_files_seconds_apart_are_two_shots() {
        assert!(two_shots(Some(0), Some(5_000)));
        assert!(
            !two_shots(Some(0), Some(800)),
            "the same moment, a copy keeps it"
        );
        assert!(!two_shots(Some(0), None), "a copy without camera data");
    }
}
