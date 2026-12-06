//! Making photos searchable, in the background: for each photo and video the server decodes its
//! 2048-pixel preview once (the original only when no preview came), works out its search vector
//! and reads the text in it. A few at a time between editing tasks, newest first, so new photos
//! are searchable within seconds and the rest follows over a night. Which models did the work is
//! kept per photo (`search_model`, `text_model`); another model picked later does it again.

use std::sync::Arc;

use anyhow::{Context, Result, bail};
use image::DynamicImage;
use sqlx::Row;

use super::{
    catalog::{Role, Task},
    embed::{self, Spec},
    fake,
    ocr::{self, Dictionary, Line},
    tasks::Runner,
};
use crate::{
    db::{Db, now_ms},
    library::{
        assets,
        paths::{MediaKind, MediaType},
    },
};

/// Photos looked at in one go before editing tasks get their turn.
const BATCH: i64 = 8;
/// A photo without a preview waits this long for the phone's (or the server's own) before its
/// original is decoded instead.
const WAIT_FOR_PREVIEW_MS: i64 = 10 * 60_000;
/// After a day, a video without a preview is given up on.
const GIVE_UP_MS: i64 = 24 * 3_600_000;
/// The longest side the text detector looks at: photos rarely hold small text worth finding;
/// screenshots and documents do.
const TEXT_SIDE_PHOTO: u32 = 640;
const TEXT_SIDE_DENSE: u32 = 1280;
/// The working picture's longest side.
const WORKING_SIDE: u32 = 2048;

/// The search model in use.
#[derive(Clone)]
enum SearchWith {
    Model {
        id: String,
        visual: std::path::PathBuf,
        spec: Spec,
    },
    Fake,
}

impl SearchWith {
    fn id(&self) -> &str {
        match self {
            Self::Model { id, .. } => id,
            Self::Fake => fake::SEARCH_MODEL,
        }
    }
}

/// The text reader in use.
#[derive(Clone)]
enum ReadWith {
    Model {
        id: String,
        detector: std::path::PathBuf,
        reader: std::path::PathBuf,
        dictionary: Arc<Dictionary>,
    },
    Fake,
}

impl ReadWith {
    fn id(&self) -> &str {
        match self {
            Self::Model { id, .. } => id,
            Self::Fake => fake::TEXT_MODEL,
        }
    }
}

/// The search model in use, if search is on and one is installed.
pub fn search_model(
    runner_config: &crate::config::AiConfig,
    store: &super::store::Store,
) -> Option<String> {
    search_with(runner_config, store).map(|with| with.id().to_owned())
}

fn search_with(
    config: &crate::config::AiConfig,
    store: &super::store::Store,
) -> Option<SearchWith> {
    if !config.enabled || !config.search {
        return None;
    }
    if config.fake_models {
        return Some(SearchWith::Fake);
    }
    let model = super::model_for(config, store, Task::Search)?;
    let spec = embed::spec(&model.id)?;
    let visual = model.file(store.dir(), Role::Main)?;
    Some(SearchWith::Model {
        id: model.id,
        visual,
        spec,
    })
}

fn read_with(config: &crate::config::AiConfig, store: &super::store::Store) -> Option<ReadWith> {
    if !config.enabled || !config.text {
        return None;
    }
    if config.fake_models {
        return Some(ReadWith::Fake);
    }
    let model = super::model_for(config, store, Task::Text)?;
    let detector = model.file(store.dir(), Role::Main)?;
    let reader = model.file(store.dir(), Role::Second)?;
    let dictionary = model.file(store.dir(), Role::Dictionary)?;
    let dictionary = std::fs::read_to_string(&dictionary)
        .ok()
        .and_then(|text| Dictionary::from_yaml(&text).ok())?;
    Some(ReadWith::Model {
        id: model.id,
        detector,
        reader,
        dictionary: Arc::new(dictionary),
    })
}

/// A photo waiting to be looked at.
struct Waiting {
    user_id: String,
    asset_id: String,
    capture_mode: Option<String>,
    search: bool,
    text: bool,
}

/// What came out for one photo.
#[derive(Default)]
struct Found {
    vector: Option<Vec<f32>>,
    lines: Option<Vec<Line>>,
}

impl Runner {
    /// Looks at a few photos. Returns true when it did (there may be more).
    pub(super) async fn analyse(&self) -> Result<bool> {
        let search = search_with(&self.config, &self.store);
        let read = read_with(&self.config, &self.store);
        if read.is_none() && self.config.enabled && self.config.text && !self.config.fake_models {
            self.fetch_builtin(Task::Text);
        }
        if search.is_none() && read.is_none() {
            return Ok(false);
        }
        let real_models = matches!(search, Some(SearchWith::Model { .. }))
            || matches!(read, Some(ReadWith::Model { .. }));
        if real_models && super::onnx::library_path().is_none() {
            return Ok(false);
        }
        self.forget_other_models(search.as_ref(), read.as_ref())
            .await?;
        let waiting = waiting(&self.jobs.db, search.is_some(), read.is_some()).await?;
        if waiting.is_empty() {
            return Ok(false);
        }
        let threads = super::threads(&self.config);
        let sessions = &self.sessions;
        let visual = match &search {
            Some(SearchWith::Model { visual, .. }) => Some(sessions.get(visual, threads)?),
            _ => None,
        };
        let (detector, reader) = match &read {
            Some(ReadWith::Model {
                detector, reader, ..
            }) => (
                Some(sessions.get(detector, threads)?),
                Some(sessions.get(reader, threads)?),
            ),
            _ => (None, None),
        };
        let started = std::time::Instant::now();
        let count = waiting.len();
        for photo in waiting {
            let search = search.clone().filter(|_| photo.search);
            let read = read.clone().filter(|_| photo.text);
            let ctx = &self.jobs;
            let (image, png) = match self.working_picture(&photo.user_id, &photo.asset_id).await {
                Ok(picture) => picture,
                Err(error) => {
                    tracing::debug!(asset = %photo.asset_id, error = %format!("{error:#}"),
                        "not searchable: unreadable");
                    let unreadable = |id: &str| format!("{id}:unreadable");
                    mark(
                        &ctx.db,
                        &photo.asset_id,
                        search.as_ref().map(|s| unreadable(s.id())),
                        read.as_ref().map(|r| unreadable(r.id())),
                    )
                    .await?;
                    continue;
                }
            };
            let dense = matches!(
                photo.capture_mode.as_deref(),
                Some("screenshot" | "document")
            ) || png.is_some();
            let (visual, detector, reader) = (visual.clone(), detector.clone(), reader.clone());
            let (search_job, read_job) = (search.clone(), read.clone());
            let found = ctx
                .background
                .run(move || -> Result<Found> {
                    let rgb = image.to_rgb8();
                    let mut found = Found::default();
                    match &search_job {
                        Some(SearchWith::Model { spec, .. }) => {
                            let visual = visual.context("no picture model")?;
                            let mut visual =
                                visual.lock().map_err(|_| anyhow::anyhow!("model busy"))?;
                            found.vector = Some(embed::embed_image(&mut visual, &rgb, spec)?);
                        }
                        Some(SearchWith::Fake) => found.vector = Some(fake::image_vector(&rgb)),
                        None => {}
                    }
                    match &read_job {
                        Some(ReadWith::Model { dictionary, .. }) => {
                            let side = if dense {
                                TEXT_SIDE_DENSE
                            } else {
                                TEXT_SIDE_PHOTO
                            };
                            let boxes = {
                                let detector = detector.context("no text detector")?;
                                let mut detector =
                                    detector.lock().map_err(|_| anyhow::anyhow!("model busy"))?;
                                ocr::detect(&mut detector, &rgb, side)?
                            };
                            let reader = reader.context("no text reader")?;
                            let mut reader =
                                reader.lock().map_err(|_| anyhow::anyhow!("model busy"))?;
                            found.lines = Some(ocr::read(&mut reader, dictionary, &rgb, boxes)?);
                        }
                        Some(ReadWith::Fake) => {
                            let text = png.as_deref().and_then(fake::read_text);
                            found.lines = Some(
                                text.iter()
                                    .flat_map(|text| text.lines())
                                    .filter(|line| !line.trim().is_empty())
                                    .map(|line| Line {
                                        text: line.trim().to_owned(),
                                        score: 1.0,
                                        corners: [(0.0, 0.0), (1.0, 0.0), (1.0, 0.1), (0.0, 0.1)],
                                    })
                                    .collect(),
                            );
                        }
                        None => {}
                    }
                    Ok(found)
                })
                .await
                .context("making the photo searchable crashed")??;
            store(
                &ctx.db,
                &photo,
                search.as_ref().map(SearchWith::id),
                found.vector.as_deref(),
                read.as_ref().map(ReadWith::id),
                found.lines.as_deref(),
            )
            .await?;
        }
        self.search_index.note_pace(count, started.elapsed());
        Ok(true)
    }

    /// When the owner picked another model, photos are looked at again with it, and what the
    /// old one made is let go. Done once per model.
    async fn forget_other_models(
        &self,
        search: Option<&SearchWith>,
        read: Option<&ReadWith>,
    ) -> Result<()> {
        let key = format!(
            "{}|{}",
            search.map_or("", SearchWith::id),
            read.map_or("", ReadWith::id)
        );
        {
            let checked = self
                .checked_models
                .lock()
                .map_err(|_| anyhow::anyhow!("poisoned"))?;
            if *checked == key {
                return Ok(());
            }
        }
        let db = &self.jobs.db;
        if let Some(search) = search {
            let id = search.id();
            sqlx::query(
                "UPDATE assets SET search_model = NULL WHERE search_model IS NOT NULL \
                 AND search_model != ?1 AND search_model != ?1 || ':unreadable'",
            )
            .bind(id)
            .execute(db.write())
            .await?;
            sqlx::query("DELETE FROM asset_vectors WHERE model != ?")
                .bind(id)
                .execute(db.write())
                .await?;
        }
        if let Some(read) = read {
            let id = read.id();
            sqlx::query(
                "UPDATE assets SET text_model = NULL WHERE text_model IS NOT NULL \
                 AND text_model != ?1 AND text_model != ?1 || ':unreadable'",
            )
            .bind(id)
            .execute(db.write())
            .await?;
        }
        *self
            .checked_models
            .lock()
            .map_err(|_| anyhow::anyhow!("poisoned"))? = key;
        Ok(())
    }

    /// The picture to look at: the preview, else the original (photos), at most 2048 pixels
    /// on its longest side, upright. With stand-in models also the original's bytes when it is
    /// a PNG (they read their "text" from it).
    pub(super) async fn working_picture(
        &self,
        user: &str,
        asset: &str,
    ) -> Result<(DynamicImage, Option<Vec<u8>>)> {
        let ctx = &self.jobs;
        let original = assets::stored_file(&ctx.db, user, asset, "original").await?;
        let png = match &original {
            Some(file) if self.config.fake_models && file.mime == "image/png" => {
                let path = file
                    .resolve(&ctx.library, &ctx.derived)
                    .context("the original's path is invalid")?;
                Some(tokio::fs::read(path).await?)
            }
            _ => None,
        };
        let preview = assets::stored_file(&ctx.db, user, asset, "preview").await?;
        let (file, from_original) = match (preview, original) {
            (Some(preview), _) => (preview, false),
            (None, Some(original)) => (original, true),
            (None, None) => bail!("no picture"),
        };
        let path = file
            .resolve(&ctx.library, &ctx.derived)
            .context("the file's path is invalid")?;
        let media = MediaType::from_mime(&file.mime).context("unknown file type")?;
        if from_original && media.kind != MediaKind::Photo {
            bail!("a video without a preview");
        }
        let image = crate::jobs::thumbnail::decode(ctx, &path, media, None)
            .await
            .map_err(anyhow::Error::msg)?;
        let image = if image.width().max(image.height()) > WORKING_SIDE {
            ctx.background
                .run(move || shrink(&image, WORKING_SIDE))
                .await
                .context("scaling the photo crashed")??
        } else {
            image
        };
        Ok((image, png))
    }
}

/// Scales so the longest side is `side`.
fn shrink(image: &DynamicImage, side: u32) -> Result<DynamicImage> {
    use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
    let (w, h) = (image.width().max(1), image.height().max(1));
    let scale = f64::from(side) / f64::from(w.max(h));
    let (tw, th) = (
        ((f64::from(w) * scale).round() as u32).max(1),
        ((f64::from(h) * scale).round() as u32).max(1),
    );
    let source = DynamicImage::ImageRgb8(image.to_rgb8());
    let mut target = DynamicImage::new_rgb8(tw, th);
    Resizer::new()
        .resize(
            &source,
            &mut target,
            &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom)),
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(target)
}

/// Photos and videos still to look at, newest first: those with a preview, photos whose preview
/// didn't come within ten minutes, and anything older than a day (marked unreadable if it can't
/// be read).
async fn waiting(db: &Db, search: bool, text: bool) -> Result<Vec<Waiting>, sqlx::Error> {
    let now = now_ms();
    let rows = sqlx::query(
        "SELECT a.user_id, a.id, a.capture_mode, a.search_model IS NULL AS need_search, \
                a.text_model IS NULL AS need_text \
         FROM assets a \
         WHERE a.deleted_at IS NULL AND a.kind IN ('photo', 'video') \
           AND ((?1 AND a.search_model IS NULL) OR (?2 AND a.text_model IS NULL)) \
           AND (EXISTS (SELECT 1 FROM asset_files f WHERE f.asset_id = a.id AND f.role = 'preview') \
                OR (a.kind = 'photo' AND a.created_at < ?3 \
                    AND EXISTS (SELECT 1 FROM asset_files f \
                                WHERE f.asset_id = a.id AND f.role = 'original')) \
                OR a.created_at < ?4) \
         ORDER BY a.created_at DESC, a.id LIMIT ?5",
    )
    .bind(search)
    .bind(text)
    .bind(now - WAIT_FOR_PREVIEW_MS)
    .bind(now - GIVE_UP_MS)
    .bind(BATCH)
    .fetch_all(db.read())
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| Waiting {
            user_id: row.get(0),
            asset_id: row.get(1),
            capture_mode: row.get(2),
            search: search && row.get::<bool, _>(3),
            text: text && row.get::<bool, _>(4),
        })
        .collect())
}

/// Records which models looked at a photo, without results (it could not be read).
async fn mark(
    db: &Db,
    asset: &str,
    search: Option<String>,
    text: Option<String>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE assets SET search_model = coalesce(?, search_model), \
             text_model = coalesce(?, text_model) WHERE id = ?",
    )
    .bind(search)
    .bind(text)
    .bind(asset)
    .execute(db.write())
    .await?;
    Ok(())
}

/// Keeps what came out for a photo (unless it was deleted for good meanwhile).
async fn store(
    db: &Db,
    photo: &Waiting,
    search_model: Option<&str>,
    vector: Option<&[f32]>,
    text_model: Option<&str>,
    lines: Option<&[Line]>,
) -> Result<()> {
    let mut tx = db.begin().await?;
    let alive: Option<(i64,)> =
        sqlx::query_as("SELECT 1 FROM assets WHERE id = ? AND deleted_at IS NULL")
            .bind(&photo.asset_id)
            .fetch_optional(&mut *tx)
            .await?;
    if alive.is_none() {
        return Ok(());
    }
    if let (Some(model), Some(vector)) = (search_model, vector) {
        // Made again: a new row (with a higher number), so the search index sees it.
        sqlx::query(
            "DELETE FROM asset_vectors WHERE asset_id = ? AND model = ? AND kind = 'photo'",
        )
        .bind(&photo.asset_id)
        .bind(model)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO asset_vectors (asset_id, user_id, model, kind, embedding) \
             VALUES (?, ?, ?, 'photo', ?)",
        )
        .bind(&photo.asset_id)
        .bind(&photo.user_id)
        .bind(model)
        .bind(embed::to_blob(vector))
        .execute(&mut *tx)
        .await?;
        sqlx::query("UPDATE assets SET search_model = ? WHERE id = ?")
            .bind(model)
            .bind(&photo.asset_id)
            .execute(&mut *tx)
            .await?;
    }
    if let (Some(model), Some(lines)) = (text_model, lines) {
        if lines.is_empty() {
            sqlx::query("DELETE FROM asset_text WHERE asset_id = ?")
                .bind(&photo.asset_id)
                .execute(&mut *tx)
                .await?;
        } else {
            sqlx::query(
                "INSERT INTO asset_text (asset_id, user_id, model, text, lines_json) \
                 VALUES (?, ?, ?, ?, ?) \
                 ON CONFLICT (asset_id) DO UPDATE SET model = excluded.model, \
                     text = excluded.text, lines_json = excluded.lines_json",
            )
            .bind(&photo.asset_id)
            .bind(&photo.user_id)
            .bind(model)
            .bind(ocr::text_of(lines))
            .bind(serde_json::to_string(lines)?)
            .execute(&mut *tx)
            .await?;
        }
        sqlx::query("UPDATE assets SET text_model = ? WHERE id = ?")
            .bind(model)
            .bind(&photo.asset_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(())
}

/// How far making the library searchable has come, for one account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    /// Photos and videos (not deleted for good).
    pub total: i64,
    /// Ones with a search vector of the model in use.
    pub searchable: i64,
    /// Ones whose text was read.
    pub text_done: i64,
}

/// The account's progress with the models in use (`None`: that part is off).
pub async fn progress(
    db: &Db,
    user_id: &str,
    search_model: Option<&str>,
    text_model: Option<&str>,
) -> Result<Progress, sqlx::Error> {
    let row = sqlx::query(
        "SELECT count(*), \
                coalesce(sum(search_model = ?2 OR search_model = ?2 || ':unreadable'), 0), \
                coalesce(sum(text_model = ?3 OR text_model = ?3 || ':unreadable'), 0) \
         FROM assets WHERE user_id = ?1 AND deleted_at IS NULL AND kind IN ('photo', 'video')",
    )
    .bind(user_id)
    .bind(search_model.unwrap_or(""))
    .bind(text_model.unwrap_or(""))
    .fetch_one(db.read())
    .await?;
    Ok(Progress {
        total: row.get(0),
        searchable: row.get(1),
        text_done: row.get(2),
    })
}

/// The text reader in use (its id), if text reading is on and it is installed.
pub fn text_model(config: &crate::config::AiConfig, store: &super::store::Store) -> Option<String> {
    read_with(config, store).map(|with| with.id().to_owned())
}

/// Turns some words into a search vector with the model in use: `(model id, vector)`, or `None`
/// when search is off or no model is installed.
pub fn embed_words(
    config: &crate::config::AiConfig,
    store: &super::store::Store,
    sessions: &super::onnx::Sessions,
    words: &str,
) -> Result<Option<(String, Vec<f32>)>> {
    let Some(with) = search_with(config, store) else {
        return Ok(None);
    };
    match with {
        SearchWith::Fake => Ok(Some((
            fake::SEARCH_MODEL.to_owned(),
            fake::text_vector(words),
        ))),
        SearchWith::Model { id, spec, .. } => {
            let model = store.get(&id).context("the search model went away")?;
            let (Some(text), Some(tokenizer)) = (
                model.file(store.dir(), Role::TextEncoder),
                model.file(store.dir(), Role::Tokenizer),
            ) else {
                bail!("the search model has no text part");
            };
            let keep = config.search_keep_loaded;
            let tokens = sessions.tokens(&tokenizer, spec, keep)?;
            let session = sessions.get_kept(&text, super::threads(config), keep)?;
            let mut session = session.lock().map_err(|_| anyhow::anyhow!("model busy"))?;
            let vector = embed::embed_text(&mut session, &tokens, words)?;
            Ok(Some((id, vector)))
        }
    }
}

/// How sure a match must be for the model (its vectors spread differently).
pub fn threshold(model: &str) -> crate::library::search::Threshold {
    use crate::library::search::Threshold;
    match model {
        fake::SEARCH_MODEL => Threshold {
            min: fake::MIN_SCORE,
            floor: fake::MIN_SCORE,
        },
        id => embed::spec(id).map_or(
            Threshold {
                min: 0.2,
                floor: 0.2,
            },
            |spec| Threshold {
                min: spec.min_score,
                floor: spec.floor,
            },
        ),
    }
}
