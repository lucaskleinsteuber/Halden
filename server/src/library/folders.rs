//! Folders for albums, inside each other (Trips › 2026 › Italy). A folder only groups albums and
//! other folders; deleting one moves what was in it up one level, so no album is ever lost with
//! a folder. Folders share the counter of assets and albums, so devices get them with the same
//! sync.

use serde::Serialize;
use sqlx::SqliteConnection;

use crate::{
    db::{Db, now_ms},
    library::{albums, assets},
};

/// Folders inside folders, at most this deep.
pub const MAX_DEPTH: usize = 16;

#[derive(Debug, Clone, Serialize, PartialEq, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// The folder it is in; `null` at the top.
    pub parent_id: Option<String>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub seq: i64,
    pub deleted_at: Option<i64>,
}

macro_rules! folder_columns {
    () => {
        "id, name, parent_id, sort_order, created_at, updated_at, seq, deleted_at"
    };
}

/// What went wrong with a folder change.
#[derive(Debug, PartialEq, Eq)]
pub enum FolderError {
    NotFound,
    /// The id is used by another account.
    Taken,
    /// The parent is missing, deleted, or the folder itself or one inside it.
    BadParent,
    TooDeep,
}

/// What to change. A missing field stays as it is.
#[derive(Debug, Default)]
pub struct FolderChange {
    pub name: Option<String>,
    /// `Some(None)`: to the top.
    pub parent_id: Option<Option<String>>,
    pub sort_order: Option<i64>,
}

pub async fn list(db: &Db, user_id: &str) -> Result<Vec<Folder>, sqlx::Error> {
    sqlx::query_as::<_, Folder>(concat!(
        "SELECT ",
        folder_columns!(),
        " FROM album_folders WHERE user_id = ? AND deleted_at IS NULL \
         ORDER BY sort_order, name COLLATE NOCASE, id"
    ))
    .bind(user_id)
    .fetch_all(db.read())
    .await
}

pub async fn get(db: &Db, user_id: &str, id: &str) -> Result<Option<Folder>, sqlx::Error> {
    let mut conn = db.read().acquire().await?;
    row(&mut conn, user_id, id).await
}

async fn row(
    conn: &mut SqliteConnection,
    user_id: &str,
    id: &str,
) -> Result<Option<Folder>, sqlx::Error> {
    sqlx::query_as::<_, Folder>(concat!(
        "SELECT ",
        folder_columns!(),
        " FROM album_folders WHERE id = ? AND user_id = ?"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await
}

/// The folders from `id` up to the top (`id` first). Stops at a missing or deleted one.
async fn ancestors(
    conn: &mut SqliteConnection,
    user_id: &str,
    id: &str,
) -> Result<Vec<String>, sqlx::Error> {
    let mut chain = Vec::new();
    let mut next = Some(id.to_owned());
    while let Some(current) = next {
        if chain.contains(&current) || chain.len() > MAX_DEPTH + 1 {
            break;
        }
        match row(conn, user_id, &current).await? {
            Some(folder) if folder.deleted_at.is_none() => {
                next = folder.parent_id;
                chain.push(current);
            }
            _ => break,
        }
    }
    Ok(chain)
}

/// Deepest level below `id` (0: no folders inside).
async fn depth_below(
    conn: &mut SqliteConnection,
    user_id: &str,
    id: &str,
) -> Result<usize, sqlx::Error> {
    let mut level = vec![id.to_owned()];
    let mut depth = 0;
    while !level.is_empty() && depth <= MAX_DEPTH {
        let ids = serde_json::to_string(&level).unwrap_or_else(|_| "[]".into());
        let children: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM album_folders WHERE user_id = ? AND deleted_at IS NULL \
             AND parent_id IN (SELECT value FROM json_each(?))",
        )
        .bind(user_id)
        .bind(ids)
        .fetch_all(&mut *conn)
        .await?;
        if children.is_empty() {
            break;
        }
        depth += 1;
        level = children.into_iter().map(|(id,)| id).collect();
    }
    Ok(depth)
}

/// Checks that `parent` may hold `folder` (`folder` is `None` for a new one).
async fn check_parent(
    conn: &mut SqliteConnection,
    user_id: &str,
    parent: &str,
    folder: Option<&str>,
) -> Result<Result<(), FolderError>, sqlx::Error> {
    let chain = ancestors(conn, user_id, parent).await?;
    if chain.first().map(String::as_str) != Some(parent) {
        return Ok(Err(FolderError::BadParent));
    }
    if let Some(folder) = folder {
        // Not into itself or into a folder inside it.
        if chain.iter().any(|id| id == folder) {
            return Ok(Err(FolderError::BadParent));
        }
        let below = depth_below(conn, user_id, folder).await?;
        if chain.len() + 1 + below > MAX_DEPTH {
            return Ok(Err(FolderError::TooDeep));
        }
    } else if chain.len() + 1 > MAX_DEPTH {
        return Ok(Err(FolderError::TooDeep));
    }
    Ok(Ok(()))
}

/// A new folder. Creating it again with the same id gives the one already there (`false`).
pub async fn create(
    db: &Db,
    user_id: &str,
    id: &str,
    name: &str,
    parent_id: Option<&str>,
) -> Result<Result<(Folder, bool), FolderError>, sqlx::Error> {
    let mut tx = db.begin().await?;
    let existing: Option<(String,)> =
        sqlx::query_as("SELECT user_id FROM album_folders WHERE id = ?")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    if let Some((owner,)) = existing {
        tx.rollback().await?;
        if owner != user_id {
            return Ok(Err(FolderError::Taken));
        }
        let folder = get(db, user_id, id).await?.expect("it is there");
        return Ok(Ok((folder, false)));
    }
    if let Some(parent) = parent_id
        && let Err(error) = check_parent(&mut tx, user_id, parent, None).await?
    {
        return Ok(Err(error));
    }
    let now = now_ms();
    let seq = assets::next_seq(&mut tx).await?;
    sqlx::query(
        "INSERT INTO album_folders (id, user_id, name, parent_id, sort_order, created_at, \
             updated_at, seq) VALUES (?, ?, ?, ?, 0, ?, ?, ?)",
    )
    .bind(id)
    .bind(user_id)
    .bind(name)
    .bind(parent_id)
    .bind(now)
    .bind(now)
    .bind(seq)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let folder = get(db, user_id, id).await?.expect("just made");
    Ok(Ok((folder, true)))
}

pub async fn change(
    db: &Db,
    user_id: &str,
    id: &str,
    change: &FolderChange,
) -> Result<Result<Folder, FolderError>, sqlx::Error> {
    let mut tx = db.begin().await?;
    match row(&mut tx, user_id, id).await? {
        Some(folder) if folder.deleted_at.is_none() => {}
        _ => return Ok(Err(FolderError::NotFound)),
    }
    if let Some(Some(parent)) = &change.parent_id
        && let Err(error) = check_parent(&mut tx, user_id, parent, Some(id)).await?
    {
        return Ok(Err(error));
    }
    if let Some(name) = &change.name {
        sqlx::query("UPDATE album_folders SET name = ? WHERE id = ?")
            .bind(name)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(parent) = &change.parent_id {
        sqlx::query("UPDATE album_folders SET parent_id = ? WHERE id = ?")
            .bind(parent)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(order) = change.sort_order {
        sqlx::query("UPDATE album_folders SET sort_order = ? WHERE id = ?")
            .bind(order)
            .bind(id)
            .execute(&mut *tx)
            .await?;
    }
    touch(&mut tx, id).await?;
    tx.commit().await?;
    Ok(get(db, user_id, id).await?.ok_or(FolderError::NotFound))
}

/// Deletes the folder; the albums and folders in it move up to where it was. `false` if there is
/// no such folder (deleting it again answers `true`).
pub async fn delete(db: &Db, user_id: &str, id: &str) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let Some(folder) = row(&mut tx, user_id, id).await? else {
        return Ok(false);
    };
    if folder.deleted_at.is_none() {
        let children: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM album_folders WHERE user_id = ? AND parent_id = ? AND deleted_at IS NULL",
        )
        .bind(user_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        for (child,) in children {
            sqlx::query("UPDATE album_folders SET parent_id = ? WHERE id = ?")
                .bind(&folder.parent_id)
                .bind(&child)
                .execute(&mut *tx)
                .await?;
            touch(&mut tx, &child).await?;
        }
        let inside: Vec<(String,)> = sqlx::query_as(
            "SELECT id FROM albums WHERE user_id = ? AND folder_id = ? AND deleted_at IS NULL",
        )
        .bind(user_id)
        .bind(id)
        .fetch_all(&mut *tx)
        .await?;
        for (album,) in inside {
            albums::move_to(&mut tx, &album, folder.parent_id.as_deref()).await?;
        }
        sqlx::query("UPDATE album_folders SET deleted_at = ?, parent_id = NULL WHERE id = ?")
            .bind(now_ms())
            .bind(id)
            .execute(&mut *tx)
            .await?;
        touch(&mut tx, id).await?;
    }
    tx.commit().await?;
    Ok(true)
}

async fn touch(tx: &mut SqliteConnection, id: &str) -> Result<(), sqlx::Error> {
    let seq = assets::next_seq(tx).await?;
    sqlx::query("UPDATE album_folders SET seq = ?, updated_at = ? WHERE id = ?")
        .bind(seq)
        .bind(now_ms())
        .bind(id)
        .execute(&mut *tx)
        .await?;
    Ok(())
}

/// Folders of the account changed after `since`, oldest change first (deleted ones too).
pub(crate) async fn changed_since(
    tx: &mut SqliteConnection,
    user_id: &str,
    since: i64,
    limit: i64,
) -> Result<Vec<Folder>, sqlx::Error> {
    sqlx::query_as::<_, Folder>(concat!(
        "SELECT ",
        folder_columns!(),
        " FROM album_folders WHERE user_id = ? AND seq > ? ORDER BY seq LIMIT ?"
    ))
    .bind(user_id)
    .bind(since)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await
}
