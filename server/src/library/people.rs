//! People: faces found in the photos (see `ai::faces`), grouped by who they are. A new face joins
//! the person whose faces it resembles most; two alike faces without a person make a new one.
//! What the owner sets by hand (a name, "this is X", "this is not X", merging) always wins over
//! the automatic grouping.

use std::collections::HashMap;

use serde::Serialize;
use sqlx::SqliteConnection;

use crate::{
    ai::faces::{Face, SAME_PERSON, similarity_of},
    db::{Db, now_ms},
};

/// The longest name, in characters.
pub const MAX_NAME: usize = 200;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub name: Option<String>,
    pub hidden: bool,
    /// Photos they are in (not hidden ones, not in the trash).
    pub photo_count: i64,
    /// The face shown for them.
    pub cover: Option<FaceSpot>,
    pub updated_at: i64,
}

/// A face in one photo.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct FaceSpot {
    pub id: String,
    pub asset_id: String,
    pub person_id: Option<String>,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub manual: bool,
}

fn to_blob(embedding: &[f32]) -> Vec<u8> {
    embedding.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn from_blob(blob: &[u8]) -> Vec<f32> {
    let (chunks, _) = blob.as_chunks::<4>();
    chunks.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

/// What is known about the account's faces, for grouping new ones.
pub struct Known {
    /// Faces with a person: (person, description).
    people: Vec<(String, Vec<f32>)>,
    /// Faces without one: (face id, description).
    loose: Vec<(String, Vec<f32>)>,
}

impl Known {
    pub async fn load(db: &Db, user_id: &str) -> Result<Self, sqlx::Error> {
        let rows: Vec<(String, Option<String>, Vec<u8>)> = sqlx::query_as(
            "SELECT id, person_id, embedding FROM faces WHERE user_id = ? AND embedding IS NOT NULL",
        )
        .bind(user_id)
        .fetch_all(db.read())
        .await?;
        let mut known = Self {
            people: Vec::new(),
            loose: Vec::new(),
        };
        for (id, person, blob) in rows {
            let embedding = from_blob(&blob);
            match person {
                Some(person) => known.people.push((person, embedding)),
                None => known.loose.push((id, embedding)),
            }
        }
        Ok(known)
    }

    /// The person a face belongs to, by the most alike of their faces (the three best on
    /// average, so one look-alike photo doesn't decide).
    fn best_person(&self, embedding: &[f32], not: Option<&str>) -> Option<(String, f32)> {
        let mut scores: HashMap<&str, Vec<f32>> = HashMap::new();
        for (person, other) in &self.people {
            if Some(person.as_str()) == not {
                continue;
            }
            scores
                .entry(person)
                .or_default()
                .push(similarity_of(embedding, other));
        }
        scores
            .into_iter()
            .map(|(person, mut sims)| {
                sims.sort_by(|a, b| b.total_cmp(a));
                let top = &sims[..sims.len().min(3)];
                (
                    person.to_owned(),
                    top.iter().sum::<f32>() / top.len() as f32,
                )
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }

    fn best_loose(&self, embedding: &[f32]) -> Option<(String, f32)> {
        self.loose
            .iter()
            .map(|(id, other)| (id.clone(), similarity_of(embedding, other)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/// Stores the faces found in a photo (replacing what an earlier look found, except faces set by
/// hand) and groups them.
pub async fn store_faces(
    db: &Db,
    known: &mut Known,
    user_id: &str,
    asset_id: &str,
    model: &str,
    faces: &[Face],
) -> Result<(), sqlx::Error> {
    let mut tx = db.begin().await?;
    sqlx::query("DELETE FROM faces WHERE asset_id = ? AND manual = 0")
        .bind(asset_id)
        .execute(&mut *tx)
        .await?;
    let now = now_ms();
    for face in faces {
        let id = uuid::Uuid::new_v4().to_string();
        let mut person = None;
        if let Some((best, score)) = known.best_person(&face.embedding, None)
            && score >= SAME_PERSON
        {
            person = Some(best);
        } else if let Some((other, score)) = known.best_loose(&face.embedding)
            && score >= SAME_PERSON
        {
            // Two alike faces: a new person for both.
            let new = uuid::Uuid::new_v4().to_string();
            sqlx::query(
                "INSERT INTO people (id, user_id, created_at, updated_at) VALUES (?, ?, ?, ?)",
            )
            .bind(&new)
            .bind(user_id)
            .bind(now)
            .bind(now)
            .execute(&mut *tx)
            .await?;
            sqlx::query("UPDATE faces SET person_id = ? WHERE id = ? AND person_id IS NULL")
                .bind(&new)
                .bind(&other)
                .execute(&mut *tx)
                .await?;
            if let Some(index) = known.loose.iter().position(|(id, _)| *id == other) {
                let (_, embedding) = known.loose.swap_remove(index);
                known.people.push((new.clone(), embedding));
            }
            person = Some(new);
        }
        sqlx::query(
            "INSERT INTO faces (id, asset_id, user_id, person_id, x, y, width, height, score, \
                 embedding, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&id)
        .bind(asset_id)
        .bind(user_id)
        .bind(&person)
        .bind(f64::from(face.x))
        .bind(f64::from(face.y))
        .bind(f64::from(face.width))
        .bind(f64::from(face.height))
        .bind(f64::from(face.score))
        .bind(to_blob(&face.embedding))
        .bind(now)
        .execute(&mut *tx)
        .await?;
        match &person {
            Some(person) => {
                known.people.push((person.clone(), face.embedding.clone()));
                touch(&mut tx, person).await?;
            }
            None => known.loose.push((id, face.embedding.clone())),
        }
    }
    sqlx::query("UPDATE assets SET faces_model = ? WHERE id = ?")
        .bind(model)
        .bind(asset_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await
}

/// Photos of the account no face model has looked at yet (that have their original here).
pub async fn waiting(db: &Db, limit: i64) -> Result<Vec<(String, String)>, sqlx::Error> {
    sqlx::query_as(
        "SELECT a.user_id, a.id FROM assets a \
         WHERE a.kind = 'photo' AND a.faces_model IS NULL AND a.deleted_at IS NULL \
           AND EXISTS (SELECT 1 FROM asset_files f WHERE f.asset_id = a.id AND f.role = 'original') \
         ORDER BY a.created_at DESC LIMIT ?",
    )
    .bind(limit)
    .fetch_all(db.read())
    .await
}

/// The account's photos nobody has looked at for faces yet (newest first, at most `limit`),
/// for one of its devices to do, and how many there are in all.
pub async fn waiting_for_device(
    db: &Db,
    user_id: &str,
    limit: i64,
) -> Result<(Vec<String>, i64), sqlx::Error> {
    macro_rules! waiting {
        () => {
            "FROM assets a WHERE a.user_id = ?1 AND a.kind = 'photo' AND a.faces_model IS NULL \
             AND a.deleted_at IS NULL AND a.trashed_at IS NULL AND EXISTS \
             (SELECT 1 FROM asset_files f WHERE f.asset_id = a.id AND f.role = 'preview')"
        };
    }
    let ids: Vec<(String,)> = sqlx::query_as(concat!(
        "SELECT a.id ",
        waiting!(),
        " ORDER BY a.taken_at DESC, a.id LIMIT ?2"
    ))
    .bind(user_id)
    .bind(limit)
    .fetch_all(db.read())
    .await?;
    let (remaining,): (i64,) = sqlx::query_as(concat!("SELECT count(*) ", waiting!()))
        .bind(user_id)
        .fetch_one(db.read())
        .await?;
    Ok((ids.into_iter().map(|(id,)| id).collect(), remaining))
}

/// Keeps the faces a device found in a photo and groups them, unless the photo was looked at
/// already. `false`: the account has no such photo.
pub async fn store_from_device(
    db: &Db,
    user_id: &str,
    asset_id: &str,
    model: &str,
    faces: &[Face],
) -> Result<bool, sqlx::Error> {
    let found: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT faces_model FROM assets WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(asset_id)
    .bind(user_id)
    .fetch_optional(db.read())
    .await?;
    let Some((done,)) = found else {
        return Ok(false);
    };
    if done.is_none() {
        let mut known = Known::load(db, user_id).await?;
        store_faces(db, &mut known, user_id, asset_id, model, faces).await?;
    }
    Ok(true)
}

/// Marks a photo as looked at without faces (it could not be read).
pub async fn skip(db: &Db, asset_id: &str, model: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE assets SET faces_model = ? WHERE id = ?")
        .bind(format!("{model}:unreadable"))
        .bind(asset_id)
        .execute(db.write())
        .await?;
    Ok(())
}

async fn touch(tx: &mut SqliteConnection, person: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE people SET updated_at = ? WHERE id = ?")
        .bind(now_ms())
        .bind(person)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

macro_rules! visible {
    () => {
        "a.deleted_at IS NULL AND a.trashed_at IS NULL AND a.hidden_at IS NULL"
    };
}

/// The account's people with at least one photo, named ones first, then by how often they
/// appear. Hidden people only with `with_hidden`.
pub async fn list(db: &Db, user_id: &str, with_hidden: bool) -> Result<Vec<Person>, sqlx::Error> {
    #[derive(sqlx::FromRow)]
    struct Row {
        id: String,
        name: Option<String>,
        hidden: bool,
        cover_face_id: Option<String>,
        updated_at: i64,
        photos: i64,
    }
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT p.id, p.name, p.hidden, p.cover_face_id, p.updated_at, \
             (SELECT count(DISTINCT f.asset_id) FROM faces f JOIN assets a ON a.id = f.asset_id \
              WHERE f.person_id = p.id AND ",
        visible!(),
        ") AS photos FROM people p WHERE p.user_id = ?1 AND (?2 OR p.hidden = 0)"
    ))
    .bind(user_id)
    .bind(with_hidden)
    .fetch_all(db.read())
    .await?;
    let mut people = Vec::with_capacity(rows.len());
    for row in rows.into_iter().filter(|r| r.photos > 0) {
        let cover = cover(db, &row.id, row.cover_face_id.as_deref()).await?;
        people.push(Person {
            id: row.id,
            name: row.name,
            hidden: row.hidden,
            photo_count: row.photos,
            cover,
            updated_at: row.updated_at,
        });
    }
    people.sort_by(|a, b| {
        b.name
            .is_some()
            .cmp(&a.name.is_some())
            .then(b.photo_count.cmp(&a.photo_count))
            .then(a.id.cmp(&b.id))
    });
    Ok(people)
}

/// The chosen face, else the biggest, clearest one.
async fn cover(
    db: &Db,
    person: &str,
    chosen: Option<&str>,
) -> Result<Option<FaceSpot>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT f.id, f.asset_id, f.person_id, f.x, f.y, f.width, f.height, f.manual \
         FROM faces f JOIN assets a ON a.id = f.asset_id WHERE f.person_id = ?1 AND ",
        visible!(),
        " ORDER BY (f.id = ?2) DESC, f.score * f.width * f.height DESC LIMIT 1"
    ))
    .bind(person)
    .bind(chosen.unwrap_or(""))
    .fetch_optional(db.read())
    .await
}

pub async fn exists(db: &Db, user_id: &str, person: &str) -> Result<bool, sqlx::Error> {
    let found: Option<(i64,)> = sqlx::query_as("SELECT 1 FROM people WHERE id = ? AND user_id = ?")
        .bind(person)
        .bind(user_id)
        .fetch_optional(db.read())
        .await?;
    Ok(found.is_some())
}

/// The photos a person is in, newest first.
pub async fn photos(db: &Db, user_id: &str, person: &str) -> Result<Vec<String>, sqlx::Error> {
    let rows: Vec<(String,)> = sqlx::query_as(concat!(
        "SELECT a.id FROM faces f JOIN assets a ON a.id = f.asset_id \
         WHERE f.person_id = ?1 AND a.user_id = ?2 AND ",
        visible!(),
        " GROUP BY a.id ORDER BY max(coalesce(a.edit_taken_at, a.taken_at)) DESC"
    ))
    .bind(person)
    .bind(user_id)
    .fetch_all(db.read())
    .await?;
    Ok(rows.into_iter().map(|(id,)| id).collect())
}

/// The faces in one photo of the account.
pub async fn faces_in(
    db: &Db,
    user_id: &str,
    asset_id: &str,
) -> Result<Vec<FaceSpot>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, asset_id, person_id, x, y, width, height, manual FROM faces \
         WHERE asset_id = ? AND user_id = ? ORDER BY x",
    )
    .bind(asset_id)
    .bind(user_id)
    .fetch_all(db.read())
    .await
}

/// Name (`Some(None)` removes it), hidden, cover. `false` if there is no such person.
pub async fn change(
    db: &Db,
    user_id: &str,
    person: &str,
    name: Option<Option<String>>,
    hidden: Option<bool>,
    cover_face: Option<Option<String>>,
) -> Result<bool, sqlx::Error> {
    if !exists(db, user_id, person).await? {
        return Ok(false);
    }
    let mut tx = db.begin().await?;
    if let Some(name) = name {
        sqlx::query("UPDATE people SET name = ? WHERE id = ?")
            .bind(name)
            .bind(person)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(hidden) = hidden {
        sqlx::query("UPDATE people SET hidden = ? WHERE id = ?")
            .bind(hidden)
            .bind(person)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(cover) = cover_face {
        sqlx::query("UPDATE people SET cover_face_id = ? WHERE id = ?")
            .bind(cover)
            .bind(person)
            .execute(&mut *tx)
            .await?;
    }
    touch(&mut tx, person).await?;
    tx.commit().await?;
    Ok(true)
}

/// Puts the faces of `from` into `into` and removes `from` (they were the same person). People
/// of other accounts are skipped. `false` if `into` isn't the account's.
pub async fn merge(
    db: &Db,
    user_id: &str,
    into: &str,
    from: &[String],
) -> Result<bool, sqlx::Error> {
    if !exists(db, user_id, into).await? {
        return Ok(false);
    }
    let mut tx = db.begin().await?;
    for other in from.iter().filter(|o| o.as_str() != into) {
        let mine: Option<(Option<String>,)> =
            sqlx::query_as("SELECT name FROM people WHERE id = ? AND user_id = ?")
                .bind(other)
                .bind(user_id)
                .fetch_optional(&mut *tx)
                .await?;
        let Some((name,)) = mine else { continue };
        sqlx::query("UPDATE faces SET person_id = ? WHERE person_id = ?")
            .bind(into)
            .bind(other)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE faces SET not_person_id = NULL WHERE not_person_id = ?")
            .bind(other)
            .execute(&mut *tx)
            .await?;
        // The kept person gets a name if only the other one had one.
        sqlx::query("UPDATE people SET name = coalesce(name, ?) WHERE id = ?")
            .bind(name)
            .bind(into)
            .execute(&mut *tx)
            .await?;
        sqlx::query("DELETE FROM people WHERE id = ?")
            .bind(other)
            .execute(&mut *tx)
            .await?;
    }
    touch(&mut tx, into).await?;
    tx.commit().await?;
    Ok(true)
}

/// Says by hand who a face is (`None`: "this is not who it was given to"). `false` if the face
/// or the person isn't the account's.
pub async fn assign(
    db: &Db,
    user_id: &str,
    face: &str,
    person: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let current: Option<(Option<String>,)> =
        sqlx::query_as("SELECT person_id FROM faces WHERE id = ? AND user_id = ?")
            .bind(face)
            .bind(user_id)
            .fetch_optional(db.read())
            .await?;
    let Some((current,)) = current else {
        return Ok(false);
    };
    if let Some(person) = person
        && !exists(db, user_id, person).await?
    {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE faces SET person_id = ?, manual = 1, \
             not_person_id = CASE WHEN ? IS NULL THEN ? ELSE NULL END WHERE id = ?",
    )
    .bind(person)
    .bind(person)
    .bind(&current)
    .bind(face)
    .execute(db.write())
    .await?;
    Ok(true)
}

/// A face marked by hand where the finder found none, given to a person (or a new one with
/// `name`). Returns the face.
#[allow(clippy::too_many_arguments)]
pub async fn add_by_hand(
    db: &Db,
    user_id: &str,
    asset_id: &str,
    spot: (f64, f64, f64, f64),
    person: Option<&str>,
    name: Option<&str>,
) -> Result<Option<FaceSpot>, sqlx::Error> {
    let owned: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM assets WHERE id = ? AND user_id = ? AND deleted_at IS NULL")
            .bind(asset_id)
            .bind(user_id)
            .fetch_optional(db.read())
            .await?;
    if owned.is_none() {
        return Ok(None);
    }
    let mut tx = db.begin().await?;
    let now = now_ms();
    let person = match (person, name) {
        (Some(person), _) => {
            let mine: Option<(i64,)> =
                sqlx::query_as("SELECT 1 FROM people WHERE id = ? AND user_id = ?")
                    .bind(person)
                    .bind(user_id)
                    .fetch_optional(&mut *tx)
                    .await?;
            if mine.is_none() {
                return Ok(None);
            }
            Some(person.to_owned())
        }
        (None, Some(name)) => {
            let id = uuid::Uuid::new_v4().to_string();
            sqlx::query("INSERT INTO people (id, user_id, name, created_at, updated_at) VALUES (?, ?, ?, ?, ?)")
                .bind(&id)
                .bind(user_id)
                .bind(name)
                .bind(now)
                .bind(now)
                .execute(&mut *tx)
                .await?;
            Some(id)
        }
        (None, None) => None,
    };
    let id = uuid::Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO faces (id, asset_id, user_id, person_id, x, y, width, height, score, manual, \
             created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, 1, 1, ?)",
    )
    .bind(&id)
    .bind(asset_id)
    .bind(user_id)
    .bind(&person)
    .bind(spot.0)
    .bind(spot.1)
    .bind(spot.2)
    .bind(spot.3)
    .bind(now)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(faces_in(db, user_id, asset_id)
        .await?
        .into_iter()
        .find(|f| f.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_survive_the_database() {
        let embedding = vec![0.5f32, -0.25, 1.0e-6, 3.0];
        assert_eq!(from_blob(&to_blob(&embedding)), embedding);
    }

    fn unit(values: &[f32]) -> Vec<f32> {
        let norm = values.iter().map(|v| v * v).sum::<f32>().sqrt();
        values.iter().map(|v| v / norm).collect()
    }

    #[test]
    fn a_face_goes_to_the_most_alike_person() {
        let known = Known {
            people: vec![
                ("anna".into(), unit(&[1.0, 0.0, 0.0])),
                ("anna".into(), unit(&[0.9, 0.1, 0.0])),
                ("ben".into(), unit(&[0.0, 1.0, 0.0])),
            ],
            loose: vec![("f1".into(), unit(&[0.0, 0.0, 1.0]))],
        };
        let (person, score) = known.best_person(&unit(&[0.95, 0.05, 0.0]), None).unwrap();
        assert_eq!(person, "anna");
        assert!(score > 0.9);
        // "This is not Anna": the next best.
        assert_eq!(
            known
                .best_person(&unit(&[0.95, 0.05, 0.0]), Some("anna"))
                .unwrap()
                .0,
            "ben"
        );
        assert_eq!(known.best_loose(&unit(&[0.0, 0.1, 1.0])).unwrap().0, "f1");
    }
}
