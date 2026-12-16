//! Versions of a photo made by editing with a model (on the iPhone; older ones also erased or
//! changed by text on the server). The original never changes: a version is a
//! file of its own (on the fast disk, named by its hash), and the asset says which one it shows
//! (`versionId`, `null` for the original). Every version file says in its metadata that it was
//! made with a model (IPTC `DigitalSourceType` = `compositeWithTrainedAlgorithmicMedia`), the
//! standard Apple, Google and others read.

use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sqlx::SqliteConnection;

use crate::{
    db::{Db, now_ms},
    fsutil,
    library::{assets, paths},
};

/// What a version is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VersionKind {
    Background,
    Erase,
    Prompt,
}

impl VersionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Erase => "erase",
            Self::Prompt => "prompt",
        }
    }
}

/// A version as the asset object carries it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub id: String,
    pub kind: String,
    pub prompt: Option<String>,
    pub model: String,
    /// Lowercase hex; the file is at `/api/v1/files/{sha256}`.
    pub sha256: String,
    pub size: i64,
    #[serde(rename = "mimeType")]
    pub mime: String,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub created_at: i64,
}

#[derive(sqlx::FromRow)]
struct Row {
    id: String,
    kind: String,
    prompt: Option<String>,
    model: String,
    sha256: Vec<u8>,
    size: i64,
    mime: String,
    width: Option<i64>,
    height: Option<i64>,
    created_at: i64,
}

impl From<Row> for Version {
    fn from(row: Row) -> Self {
        Self {
            id: row.id,
            kind: row.kind,
            prompt: row.prompt,
            model: row.model,
            sha256: hex::encode(row.sha256),
            size: row.size,
            mime: row.mime,
            width: row.width,
            height: row.height,
            created_at: row.created_at,
        }
    }
}

/// A new version, ready to store: the encoded file (the credit is added here).
pub struct NewVersion<'a> {
    pub kind: VersionKind,
    pub prompt: Option<&'a str>,
    pub model: &'a str,
    /// `image/png` or `image/jpeg`.
    pub mime: &'static str,
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// The XMP packet that marks a file as made with a model.
pub fn credit_xmp(model: &str, kind: VersionKind) -> String {
    let model = model
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' '))
        .collect::<String>();
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\
<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
<rdf:Description rdf:about=\"\" \
xmlns:Iptc4xmpExt=\"http://iptc.org/std/Iptc4xmpExt/2008-02-29/\" \
xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" \
xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\" \
Iptc4xmpExt:DigitalSourceType=\"http://cv.iptc.org/newscodes/digitalsourcetype/compositeWithTrainedAlgorithmicMedia\" \
xmp:CreatorTool=\"Halden ({kind}, {model})\" \
photoshop:Credit=\"Edited with AI\"/>\
</rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>",
        kind = kind.as_str()
    )
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Puts an XMP packet into a PNG (an `iTXt` chunk right after the header) or a JPEG (an APP1
/// segment right after the start). Other data comes back as it was.
pub fn embed_xmp(data: &[u8], xmp: &str) -> Vec<u8> {
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
    if data.starts_with(PNG) && data.len() > 33 {
        // Signature (8) + IHDR chunk (4 length + 4 type + 13 data + 4 crc).
        let split = 8 + 25;
        let mut body = b"iTXt".to_vec();
        body.extend_from_slice(b"XML:com.adobe.xmp\0\0\0\0\0");
        body.extend_from_slice(xmp.as_bytes());
        let mut out = Vec::with_capacity(data.len() + body.len() + 12);
        out.extend_from_slice(&data[..split]);
        out.extend_from_slice(&((body.len() - 4) as u32).to_be_bytes());
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
        out.extend_from_slice(&data[split..]);
        return out;
    }
    if data.starts_with(&[0xff, 0xd8]) {
        let mut payload = b"http://ns.adobe.com/xap/1.0/\0".to_vec();
        payload.extend_from_slice(xmp.as_bytes());
        if payload.len() + 2 <= usize::from(u16::MAX) {
            let mut out = Vec::with_capacity(data.len() + payload.len() + 4);
            out.extend_from_slice(&data[..2]);
            out.extend_from_slice(&[0xff, 0xe1]);
            out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
            out.extend_from_slice(&payload);
            out.extend_from_slice(&data[2..]);
            return out;
        }
    }
    data.to_vec()
}

/// Stores a new version, makes it the one shown, and tells every device (the asset changes).
/// `None` if the asset is gone.
pub async fn add(
    db: &Db,
    derived_root: &Path,
    user_id: &str,
    asset_id: &str,
    new: NewVersion<'_>,
) -> anyhow::Result<Option<Version>> {
    let data = embed_xmp(&new.data, &credit_xmp(new.model, new.kind));
    let sha: [u8; 32] = Sha256::digest(&data).into();
    let hex = hex::encode(sha);
    let extension = if new.mime == "image/png" {
        "png"
    } else {
        "jpg"
    };
    let relative = paths::derived_path(&hex, extension);
    let full = derived_root.join(&relative);
    let size = data.len() as i64;
    tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
        if !full.exists() {
            if let Some(folder) = full.parent() {
                std::fs::create_dir_all(folder)?;
            }
            fsutil::write_atomic(&full, &data, 0o640)?;
        }
        Ok(())
    })
    .await??;

    let id = uuid::Uuid::new_v4().to_string();
    let mut tx = db.begin().await?;
    let live: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM assets WHERE id = ? AND user_id = ? AND deleted_at IS NULL")
            .bind(asset_id)
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    if live.is_none() {
        return Ok(None);
    }
    sqlx::query(
        "INSERT INTO asset_versions (id, asset_id, user_id, kind, prompt, model, sha256, size, \
             mime, path, width, height, created_at) \
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(asset_id)
    .bind(user_id)
    .bind(new.kind.as_str())
    .bind(new.prompt)
    .bind(new.model)
    .bind(sha.as_slice())
    .bind(size)
    .bind(new.mime)
    .bind(relative.to_string_lossy().as_ref())
    .bind(i64::from(new.width))
    .bind(i64::from(new.height))
    .bind(now_ms())
    .execute(&mut *tx)
    .await?;
    sqlx::query("UPDATE assets SET version_id = ? WHERE id = ?")
        .bind(&id)
        .bind(asset_id)
        .execute(&mut *tx)
        .await?;
    refresh(&mut tx, asset_id).await?;
    tx.commit().await?;
    Ok(list(db, asset_id).await?.into_iter().find(|v| v.id == id))
}

/// The versions of an asset, oldest first.
pub async fn list(db: &Db, asset_id: &str) -> Result<Vec<Version>, sqlx::Error> {
    let rows = sqlx::query_as::<_, Row>(
        "SELECT id, kind, prompt, model, sha256, size, mime, width, height, created_at \
         FROM asset_versions WHERE asset_id = ? ORDER BY created_at, id",
    )
    .bind(asset_id)
    .fetch_all(db.read())
    .await?;
    Ok(rows.into_iter().map(Version::from).collect())
}

/// Writes the versions into the asset row and gives the asset the next number, so devices get
/// the change with the sync.
pub(crate) async fn refresh(tx: &mut SqliteConnection, asset_id: &str) -> Result<(), sqlx::Error> {
    let rows = sqlx::query_as::<_, Row>(
        "SELECT id, kind, prompt, model, sha256, size, mime, width, height, created_at \
         FROM asset_versions WHERE asset_id = ? ORDER BY created_at, id",
    )
    .bind(asset_id)
    .fetch_all(&mut *tx)
    .await?;
    let versions: Vec<Version> = rows.into_iter().map(Version::from).collect();
    let json = (!versions.is_empty())
        .then(|| serde_json::to_string(&versions).ok())
        .flatten();
    sqlx::query("UPDATE assets SET versions_json = ? WHERE id = ?")
        .bind(json)
        .bind(asset_id)
        .execute(&mut *tx)
        .await?;
    assets::touch(tx, asset_id).await?;
    Ok(())
}

/// Which version the asset shows (`None`: the original). `false` if the asset or the version
/// isn't the account's.
pub async fn show(
    db: &Db,
    user_id: &str,
    asset_id: &str,
    version_id: Option<&str>,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let live: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM assets WHERE id = ? AND user_id = ? AND deleted_at IS NULL")
            .bind(asset_id)
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    if live.is_none() {
        return Ok(false);
    }
    if let Some(version) = version_id {
        let known: Option<(i64,)> =
            sqlx::query_as("SELECT 1 FROM asset_versions WHERE id = ? AND asset_id = ?")
                .bind(version)
                .bind(asset_id)
                .fetch_optional(&mut *tx)
                .await?;
        if known.is_none() {
            return Ok(false);
        }
    }
    sqlx::query("UPDATE assets SET version_id = ? WHERE id = ?")
        .bind(version_id)
        .bind(asset_id)
        .execute(&mut *tx)
        .await?;
    assets::touch(&mut tx, asset_id).await?;
    tx.commit().await?;
    Ok(true)
}

/// Deletes a version and its file (if nothing else uses it). The asset shows the original
/// again if that version was shown. `false` if there is no such version.
pub async fn remove(
    db: &Db,
    derived_root: &Path,
    user_id: &str,
    asset_id: &str,
    version_id: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx = db.begin().await?;
    let path: Option<(String,)> = sqlx::query_as(
        "SELECT path FROM asset_versions WHERE id = ? AND asset_id = ? AND user_id = ?",
    )
    .bind(version_id)
    .bind(asset_id)
    .bind(user_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((path,)) = path else {
        return Ok(false);
    };
    sqlx::query("DELETE FROM asset_versions WHERE id = ?")
        .bind(version_id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE assets SET version_id = NULL WHERE id = ? AND version_id = ?")
        .bind(asset_id)
        .bind(version_id)
        .execute(&mut *tx)
        .await?;
    refresh(&mut tx, asset_id).await?;
    tx.commit().await?;
    if assets::derived_path_users(db, &path).await? == 0
        && let Some(full) = paths::resolve(derived_root, &path)
    {
        let _ = tokio::fs::remove_file(full).await;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_credit_goes_into_png_and_jpeg() {
        let image = image::RgbImage::from_pixel(8, 8, image::Rgb([10, 20, 30]));
        let xmp = credit_xmp("lama", VersionKind::Erase);
        for format in [image::ImageFormat::Png, image::ImageFormat::Jpeg] {
            let mut plain = std::io::Cursor::new(Vec::new());
            image.write_to(&mut plain, format).unwrap();
            let marked = embed_xmp(plain.get_ref(), &xmp);
            let text = String::from_utf8_lossy(&marked);
            assert!(
                text.contains("compositeWithTrainedAlgorithmicMedia"),
                "{format:?}"
            );
            // Still a picture that decodes the same.
            let back = image::load_from_memory(&marked).unwrap().to_rgb8();
            assert_eq!(back.dimensions(), (8, 8), "{format:?}");
        }
        assert_eq!(embed_xmp(b"not an image", &xmp), b"not an image");
    }

    #[test]
    fn crc_matches_the_png_standard() {
        assert_eq!(crc32(b"IEND"), 0xae42_6082);
    }

    #[test]
    fn model_names_cannot_break_the_xml() {
        let xmp = credit_xmp("evil\"/><x>", VersionKind::Prompt);
        assert!(xmp.contains("(prompt, evilx)"));
    }
}
