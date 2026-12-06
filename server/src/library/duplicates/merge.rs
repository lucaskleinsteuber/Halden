//! Cleaning up: merging duplicates into the photo kept, setting photos apart ("not
//! duplicates"), and resolving a series (keep some, delete the rest).
//!
//! Merging gives the photo kept what it lacks from its copies (the time when theirs is surer, the
//! place, title, description, favourite, albums and the faces assigned by hand), all as corrections
//! in its history, and moves the copies to the trash with `merged_into` set. One transaction per
//! group: a group is merged whole or not at all.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::Deserialize;
use sqlx::{Row, SqliteConnection};

use super::{
    groups::{self, Facts, Kind, shown},
    look::Rect,
    matching::Map,
};
use crate::{
    db::{Db, now_ms},
    library::{
        albums, assets,
        edits::{self, Correction, NewLocation},
    },
};

/// Photos in one request at most.
pub const MOST_PHOTOS: usize = 100;

/// A group to merge: the photo to keep and its copies.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MergeGroup {
    pub keep: String,
    pub copies: Vec<String>,
}

impl MergeGroup {
    pub fn check(&self) -> Result<(), String> {
        if self.copies.is_empty() || self.copies.len() >= MOST_PHOTOS {
            return Err(format!("A group has 1 to {} copies.", MOST_PHOTOS - 1));
        }
        let mut seen = HashSet::new();
        if !std::iter::once(&self.keep)
            .chain(&self.copies)
            .all(|id| seen.insert(id))
        {
            return Err("A photo is in the group twice.".into());
        }
        Ok(())
    }
}

/// A → B composed with B → C: A → C.
fn then(first: Map, second: Map) -> Map {
    Map {
        sx: second.sx * first.sx,
        sy: second.sy * first.sy,
        tx: second.sx * first.tx + second.tx,
        ty: second.sy * first.ty + second.ty,
    }
}

/// How each copy lies on the photo kept, through the pairs that join them; `None` when a copy is
/// not (or no longer) a duplicate of the photo kept.
async fn maps_to_keep(
    conn: &mut SqliteConnection,
    user_id: &str,
    group: &MergeGroup,
) -> Result<Option<HashMap<String, Map>>, sqlx::Error> {
    let members: Vec<String> = std::iter::once(group.keep.clone())
        .chain(group.copies.iter().cloned())
        .collect();
    let members_json = serde_json::to_string(&members).unwrap_or_else(|_| "[]".into());
    let rows = sqlx::query(concat!(
        "SELECT p.a, p.b, p.sx, p.sy, p.tx, p.ty FROM duplicate_pairs p \
         JOIN assets x ON x.id = p.a JOIN assets y ON y.id = p.b \
         WHERE p.user_id = ?1 AND p.a IN (SELECT value FROM json_each(?2)) \
           AND p.b IN (SELECT value FROM json_each(?2)) AND ",
        shown!("x"),
        " AND ",
        shown!("y"),
        " AND NOT EXISTS (SELECT 1 FROM duplicate_dismissals d \
                          WHERE d.a = p.a AND d.b = p.b AND d.kind = 'duplicate')"
    ))
    .bind(user_id)
    .bind(&members_json)
    .fetch_all(&mut *conn)
    .await?;
    // Edges both ways: a → b as stored, b → a inverted.
    let mut edges: HashMap<String, Vec<(String, Map)>> = HashMap::new();
    for row in rows {
        let (a, b): (String, String) = (row.get(0), row.get(1));
        let map = Map {
            sx: row.get(2),
            sy: row.get(3),
            tx: row.get(4),
            ty: row.get(5),
        };
        edges.entry(a.clone()).or_default().push((b.clone(), map));
        edges.entry(b).or_default().push((a, map.inverse()));
    }
    // From the photo kept outwards: the map from each photo reached to the photo kept.
    let identity = Map {
        sx: 1.0,
        sy: 1.0,
        tx: 0.0,
        ty: 0.0,
    };
    let mut to_keep: HashMap<String, Map> = HashMap::from([(group.keep.clone(), identity)]);
    let mut queue = VecDeque::from([group.keep.clone()]);
    while let Some(at) = queue.pop_front() {
        let here = to_keep[&at];
        for (next, map) in edges.get(&at).into_iter().flatten() {
            if !to_keep.contains_key(next) {
                // next → at is the inverse of at → next; then at → keep.
                to_keep.insert(next.clone(), then(map.inverse(), here));
                queue.push_back(next.clone());
            }
        }
    }
    if group.copies.iter().all(|c| to_keep.contains_key(c)) {
        Ok(Some(to_keep))
    } else {
        Ok(None)
    }
}

/// Merges one group. Returns the copies moved to the trash, or `None` when the photos are not
/// (or no longer) duplicates of each other.
pub async fn merge(
    db: &Db,
    user_id: &str,
    device_id: Option<&str>,
    group: &MergeGroup,
) -> Result<Option<Vec<String>>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let Some(maps) = maps_to_keep(&mut tx, user_id, group).await? else {
        return Ok(None);
    };
    let members: Vec<String> = std::iter::once(group.keep.clone())
        .chain(group.copies.iter().cloned())
        .collect();
    let facts = groups::facts(&mut tx, user_id, &members).await?;
    let Some(keep) = facts.iter().find(|f| f.id == group.keep) else {
        return Ok(None);
    };
    let copies: Vec<&Facts> = facts.iter().filter(|f| f.id != group.keep).collect();
    if copies.len() != group.copies.len() {
        return Ok(None);
    }

    // What the photo kept lacks.
    let mut correction = Correction::default();
    if let Some((time, offset)) = groups::better_time(keep, &copies) {
        correction.taken_at = Some(time);
        correction.tz_offset_min = offset.and_then(|o| i32::try_from(o).ok());
    }
    if keep.location.is_none()
        && !keep.location_removed
        && let Some((latitude, longitude, altitude, source)) =
            copies.iter().find_map(|c| c.location)
    {
        correction.location = Some(Some(NewLocation {
            latitude,
            longitude,
            altitude,
            estimated: false,
            source: Some(source.to_owned()),
        }));
    }
    if keep.title.is_none() {
        correction.title = copies.iter().find_map(|c| c.title.clone()).map(Some);
    }
    if keep.description.is_none() {
        correction.description = copies.iter().find_map(|c| c.description.clone()).map(Some);
    }
    if !keep.favorite && copies.iter().any(|c| c.favorite) {
        correction.favorite = Some(true);
    }
    if !edits::apply_in(&mut tx, user_id, &group.keep, device_id, &correction).await? {
        return Ok(None);
    }
    albums::copy_memberships(&mut tx, user_id, &group.copies, &group.keep).await?;
    for copy in &copies {
        if copy.people > 0 {
            take_faces(&mut tx, user_id, &copy.id, &group.keep, maps[&copy.id]).await?;
        }
    }

    // The copies go to the trash, remembering where they went.
    let now = now_ms();
    let mut trashed = Vec::new();
    for copy in &group.copies {
        let moved = sqlx::query(
            "UPDATE assets SET trashed_at = ?, merged_into = ? \
             WHERE id = ? AND user_id = ? AND trashed_at IS NULL AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(&group.keep)
        .bind(copy)
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if moved > 0 {
            assets::touch(&mut tx, copy).await?;
            trashed.push(copy.clone());
        }
    }
    tx.commit().await?;
    Ok(Some(trashed))
}

/// The share of `a` that `b` covers.
fn covered(a: Rect, b: Rect) -> f64 {
    let w = (a.x + a.width).min(b.x + b.width) - a.x.max(b.x);
    let h = (a.y + a.height).min(b.y + b.height) - a.y.max(b.y);
    (w.max(0.0) * h.max(0.0)) / a.area().max(1e-9)
}

/// Faces assigned by hand on a copy go to the photo kept: to the face found at the same spot, or
/// as a new face marked by hand there.
async fn take_faces(
    tx: &mut SqliteConnection,
    user_id: &str,
    copy: &str,
    keep: &str,
    map: Map,
) -> Result<(), sqlx::Error> {
    let theirs = sqlx::query(
        "SELECT person_id, x, y, width, height FROM faces \
         WHERE asset_id = ? AND manual = 1 AND person_id IS NOT NULL",
    )
    .bind(copy)
    .fetch_all(&mut *tx)
    .await?;
    let ours = sqlx::query(
        "SELECT id, person_id, manual, x, y, width, height FROM faces WHERE asset_id = ?",
    )
    .bind(keep)
    .fetch_all(&mut *tx)
    .await?;
    let whole = Rect {
        x: 0.0,
        y: 0.0,
        width: 1.0,
        height: 1.0,
    };
    for face in theirs {
        let person: String = face.get(0);
        let spot = map.apply(Rect {
            x: face.get(1),
            y: face.get(2),
            width: face.get(3),
            height: face.get(4),
        });
        // A face mostly off the photo kept (a screenshot showed more) stays behind.
        if covered(spot, whole) < 0.5 {
            continue;
        }
        let at = ours.iter().find(|row| {
            let other = Rect {
                x: row.get(3),
                y: row.get(4),
                width: row.get(5),
                height: row.get(6),
            };
            covered(spot, other).min(covered(other, spot)) >= 0.4
        });
        match at {
            Some(row) => {
                let (id, current, manual): (String, Option<String>, bool) =
                    (row.get(0), row.get(1), row.get(2));
                if current.as_deref() == Some(person.as_str()) || (manual && current.is_some()) {
                    continue;
                }
                sqlx::query("UPDATE faces SET person_id = ?, manual = 1 WHERE id = ?")
                    .bind(&person)
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
            }
            None => {
                let x = spot.x.clamp(0.0, 1.0);
                let y = spot.y.clamp(0.0, 1.0);
                sqlx::query(
                    "INSERT INTO faces (id, asset_id, user_id, person_id, x, y, width, height, \
                         score, manual, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, 1, ?)",
                )
                .bind(uuid::Uuid::new_v4().to_string())
                .bind(keep)
                .bind(user_id)
                .bind(&person)
                .bind(x)
                .bind(y)
                .bind((spot.x + spot.width).min(1.0) - x)
                .bind((spot.y + spot.height).min(1.0) - y)
                .bind(now_ms())
                .execute(&mut *tx)
                .await?;
            }
        }
    }
    Ok(())
}

/// "Not duplicates" / "not a series": these photos are never offered together again. Returns
/// how many pairs were set apart.
pub async fn dismiss(
    db: &Db,
    user_id: &str,
    ids: &[String],
    kind: Kind,
) -> Result<u64, sqlx::Error> {
    let mut ids: Vec<&String> = ids.iter().collect();
    ids.sort();
    ids.dedup();
    let mut tx = db.begin().await?;
    let now = now_ms();
    let mut set = 0;
    for (i, a) in ids.iter().enumerate() {
        for b in &ids[i + 1..] {
            set += sqlx::query(
                "INSERT OR IGNORE INTO duplicate_dismissals (a, b, user_id, kind, at) \
                 SELECT ?1, ?2, ?3, ?4, ?5 WHERE \
                   (SELECT count(*) FROM assets WHERE id IN (?1, ?2) AND user_id = ?3 \
                      AND deleted_at IS NULL) = 2",
            )
            .bind(a)
            .bind(b)
            .bind(user_id)
            .bind(kind.as_str())
            .bind(now)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }
    }
    tx.commit().await?;
    Ok(set)
}

/// A series resolved: the photos kept, and those to delete.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Resolve {
    pub keep: Vec<String>,
    pub trash: Vec<String>,
}

impl Resolve {
    pub fn check(&self) -> Result<(), String> {
        if self.keep.is_empty() || self.trash.is_empty() {
            return Err("Keep at least one photo and delete at least one.".into());
        }
        if self.keep.len() + self.trash.len() > MOST_PHOTOS {
            return Err(format!("At most {MOST_PHOTOS} photos per request."));
        }
        let mut seen = HashSet::new();
        if !self
            .keep
            .iter()
            .chain(&self.trash)
            .all(|id| seen.insert(id))
        {
            return Err("A photo is both kept and deleted, or listed twice.".into());
        }
        Ok(())
    }
}

/// Keeps some photos of a series and moves the rest to the trash. The first photo kept gets the
/// others' albums and, if one of them was, becomes a favourite. Returns how many went to the
/// trash, or `None` if a photo is not the account's (or not shown).
pub async fn resolve(
    db: &Db,
    user_id: &str,
    device_id: Option<&str>,
    resolve: &Resolve,
) -> Result<Option<u64>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let all: Vec<String> = resolve.keep.iter().chain(&resolve.trash).cloned().collect();
    let facts = groups::facts(&mut tx, user_id, &all).await?;
    if facts.len() != all.len() {
        return Ok(None);
    }
    let first = &resolve.keep[0];
    if facts
        .iter()
        .any(|f| resolve.trash.contains(&f.id) && f.favorite)
        && facts.iter().any(|f| &f.id == first && !f.favorite)
    {
        let correction = Correction {
            favorite: Some(true),
            ..Correction::default()
        };
        edits::apply_in(&mut tx, user_id, first, device_id, &correction).await?;
    }
    albums::copy_memberships(&mut tx, user_id, &resolve.trash, first).await?;
    let now = now_ms();
    let mut trashed = 0;
    for id in &resolve.trash {
        let moved = sqlx::query(
            "UPDATE assets SET trashed_at = ? \
             WHERE id = ? AND user_id = ? AND trashed_at IS NULL AND deleted_at IS NULL",
        )
        .bind(now)
        .bind(id)
        .bind(user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if moved > 0 {
            assets::touch(&mut tx, id).await?;
            trashed += 1;
        }
    }
    tx.commit().await?;
    Ok(Some(trashed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_compose_and_invert() {
        let ab = Map {
            sx: 0.5,
            sy: 0.5,
            tx: 0.1,
            ty: 0.2,
        };
        let bc = Map {
            sx: 2.0,
            sy: 4.0,
            tx: -0.1,
            ty: 0.0,
        };
        let ac = then(ab, bc);
        let point = Rect {
            x: 0.3,
            y: 0.4,
            width: 0.1,
            height: 0.1,
        };
        let direct = ac.apply(point);
        let stepwise = bc.apply(ab.apply(point));
        assert!((direct.x - stepwise.x).abs() < 1e-12 && (direct.y - stepwise.y).abs() < 1e-12);
        let back = ab.inverse().apply(ab.apply(point));
        assert!((back.x - point.x).abs() < 1e-12 && (back.width - point.width).abs() < 1e-12);
    }

    #[test]
    fn a_group_needs_copies_and_no_photo_twice() {
        let group = |keep: &str, copies: &[&str]| MergeGroup {
            keep: keep.into(),
            copies: copies.iter().map(|c| (*c).to_owned()).collect(),
        };
        assert!(group("a", &["b"]).check().is_ok());
        assert!(group("a", &[]).check().is_err());
        assert!(group("a", &["a"]).check().is_err());
        assert!(group("a", &["b", "b"]).check().is_err());
    }
}
