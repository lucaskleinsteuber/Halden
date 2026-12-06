//! Editing with a model, in the background: a device asks (`POST /assets/{id}/ai`), the task
//! waits in `ai_tasks` (it survives restarts), one runs at a time on the lowest-priority threads,
//! and what comes out becomes a version of the photo (see `library::versions`). Devices follow a
//! task by asking for it, and learn about the new version with the sync.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use base64::Engine;
use image::{DynamicImage, GrayImage, RgbImage};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use super::{
    catalog::{Format, Role, Task},
    edit::{self, Backdrop},
    onnx::Sessions,
    store::Store,
};
use crate::{
    config::AiConfig,
    db::{Db, now_ms},
    jobs::JobContext,
    library::{
        assets,
        paths::{MediaKind, MediaType},
        versions::{self, NewVersion, VersionKind},
    },
};

/// The longest prompt, in characters.
pub const MAX_PROMPT: usize = 1000;
/// A painted mask, as PNG, at most this big (it fits the JSON limit with room to spare).
pub const MAX_MASK_BYTES: usize = 160 * 1024;
const IDLE_CHECK: Duration = Duration::from_secs(30);
/// Models that have not run for this long are closed again, so their memory is free.
const CLOSE_MODELS_AFTER: Duration = Duration::from_secs(15 * 60);

/// What a task needs besides the photo.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Params {
    /// Cutting out: what the subject stands on (standard: transparent).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backdrop: Option<Backdrop>,
    /// Erasing (required) and editing by text (optional): a PNG, white where to change, any size
    /// (it is stretched over the photo), base64.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask: Option<String>,
    /// Editing by text: what to do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
}

impl Params {
    pub fn check(&self, task: Task) -> Result<(), String> {
        match task {
            Task::Faces | Task::Search | Task::Text => {
                return Err("the server does this by itself for every photo".into());
            }
            Task::Erase if self.mask.is_none() => {
                return Err("erasing needs a mask: paint what should go".into());
            }
            Task::Prompt => {
                let prompt = self.prompt.as_deref().unwrap_or("").trim();
                if prompt.is_empty() || prompt.chars().count() > MAX_PROMPT {
                    return Err(format!(
                        "say what to do, in at most {MAX_PROMPT} characters"
                    ));
                }
            }
            _ => {}
        }
        if let Some(mask) = &self.mask {
            if mask.len() > MAX_MASK_BYTES * 4 / 3 + 4 {
                return Err("the mask is too big; send it smaller".into());
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(mask)
                .map_err(|_| "the mask is not base64".to_string())?;
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err("the mask must be a PNG".into());
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AiTask {
    pub id: String,
    pub asset_id: String,
    pub task: String,
    /// `queued`, `running`, `done`, `failed` or `cancelled`.
    pub state: String,
    /// 0 to 1, roughly.
    pub progress: f64,
    pub error: Option<String>,
    /// The version it made, once done.
    pub version_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

macro_rules! task_columns {
    () => {
        "id, asset_id, task, state, progress, error, version_id, created_at, updated_at"
    };
}

/// Queues a task for a photo of the account. `Err` with a message for the device when the asset
/// isn't a photo of the account.
pub async fn enqueue(
    db: &Db,
    user_id: &str,
    asset_id: &str,
    task: Task,
    params: &Params,
) -> Result<std::result::Result<AiTask, String>> {
    let kind: Option<(String,)> = sqlx::query_as(
        "SELECT kind FROM assets WHERE id = ? AND user_id = ? AND deleted_at IS NULL",
    )
    .bind(asset_id)
    .bind(user_id)
    .fetch_optional(db.read())
    .await?;
    match kind {
        None => return Ok(Err("not found".into())),
        Some((kind,)) if kind != "photo" => {
            return Ok(Err("only photos can be edited this way".into()));
        }
        Some(_) => {}
    }
    let id = uuid::Uuid::new_v4().to_string();
    let now = now_ms();
    sqlx::query(
        "INSERT INTO ai_tasks (id, user_id, asset_id, task, params_json, state, created_at, \
             updated_at) VALUES (?, ?, ?, ?, ?, 'queued', ?, ?)",
    )
    .bind(&id)
    .bind(user_id)
    .bind(asset_id)
    .bind(task.as_str())
    .bind(serde_json::to_string(params)?)
    .bind(now)
    .bind(now)
    .execute(db.write())
    .await?;
    Ok(Ok(get(db, user_id, &id).await?.context("just made")?))
}

pub async fn get(db: &Db, user_id: &str, id: &str) -> Result<Option<AiTask>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        task_columns!(),
        " FROM ai_tasks WHERE id = ? AND user_id = ?"
    ))
    .bind(id)
    .bind(user_id)
    .fetch_optional(db.read())
    .await
}

/// The account's tasks of the last week, newest first.
pub async fn list(db: &Db, user_id: &str) -> Result<Vec<AiTask>, sqlx::Error> {
    sqlx::query_as(concat!(
        "SELECT ",
        task_columns!(),
        " FROM ai_tasks WHERE user_id = ? AND created_at > ? \
         ORDER BY created_at DESC LIMIT 200"
    ))
    .bind(user_id)
    .bind(now_ms() - 7 * 24 * 3_600_000)
    .fetch_all(db.read())
    .await
}

/// Stops a task that hasn't finished; one that runs ends without making a version. `false` if
/// there is no such task.
pub async fn cancel(db: &Db, user_id: &str, id: &str) -> Result<bool, sqlx::Error> {
    if get(db, user_id, id).await?.is_none() {
        return Ok(false);
    }
    sqlx::query(
        "UPDATE ai_tasks SET state = 'cancelled', updated_at = ? \
         WHERE id = ? AND state IN ('queued', 'running')",
    )
    .bind(now_ms())
    .bind(id)
    .execute(db.write())
    .await?;
    Ok(true)
}

#[derive(sqlx::FromRow)]
struct Claimed {
    id: String,
    user_id: String,
    asset_id: String,
    task: String,
    params_json: String,
}

/// What the task loop needs.
pub struct Runner {
    pub jobs: Arc<JobContext>,
    pub config: AiConfig,
    pub store: Store,
    pub sessions: Sessions,
    /// Search vectors in memory, let go of when not searched for a while.
    pub search_index: crate::library::search::Index,
    /// The search models last checked for photos made with others (see `analysis`).
    pub checked_models: std::sync::Mutex<String>,
    /// Look for duplicates (`[library] find_duplicates`), even without models.
    pub find_duplicates: bool,
    /// Fingerprints and pictures for the duplicate check, in memory while it works.
    pub looks: super::looks::LookCache,
}

impl Runner {
    /// Runs tasks one after another until the server stops.
    pub async fn run(self: Arc<Self>, wake: Arc<Notify>) {
        // Tasks cut off by a stop start over.
        let _ = sqlx::query("UPDATE ai_tasks SET state = 'queued' WHERE state = 'running'")
            .execute(self.jobs.db.write())
            .await;
        loop {
            let claimed = match self.claim().await {
                Ok(claimed) => claimed,
                Err(error) => {
                    tracing::error!(%error, "could not read the editing tasks");
                    tokio::time::sleep(IDLE_CHECK).await;
                    continue;
                }
            };
            let Some(task) = claimed else {
                // Nothing asked for: look for faces and make photos searchable, a few at a
                // time, so a task someone asks for waits only briefly.
                let faces = match self.find_faces().await {
                    Ok(did) => did,
                    Err(error) => {
                        tracing::warn!(error = %format!("{error:#}"), "finding faces failed");
                        false
                    }
                };
                let searchable = match self.analyse().await {
                    Ok(did) => did,
                    Err(error) => {
                        tracing::warn!(error = %format!("{error:#}"),
                            "making photos searchable failed");
                        false
                    }
                };
                if faces || searchable {
                    continue;
                }
                self.search_index.close_idle(CLOSE_MODELS_AFTER * 2);
                self.looks.clear();
                let closed = self.sessions.close_idle(CLOSE_MODELS_AFTER);
                if closed > 0 {
                    tracing::debug!(closed, "closed models that were not used for a while");
                }
                let notified = wake.notified();
                tokio::select! {
                    () = notified => {}
                    () = tokio::time::sleep(IDLE_CHECK) => {}
                }
                continue;
            };
            let started = std::time::Instant::now();
            let result = self.work(&task).await;
            let (state, error, version) = match result {
                Ok(version) => ("done", None, version),
                Err(error) => {
                    tracing::warn!(task = %task.task, asset = %task.asset_id, error = %format!("{error:#}"),
                        "editing with a model failed");
                    ("failed", Some(format!("{error:#}")), None)
                }
            };
            tracing::info!(task = %task.task, elapsed_ms = started.elapsed().as_millis() as u64, state, "editing task finished");
            let _ = sqlx::query(
                "UPDATE ai_tasks SET state = ?, error = ?, version_id = ?, progress = 1, \
                     updated_at = ? WHERE id = ? AND state = 'running'",
            )
            .bind(state)
            .bind(error)
            .bind(version)
            .bind(now_ms())
            .bind(&task.id)
            .execute(self.jobs.db.write())
            .await;
        }
    }

    /// Looks at a few photos for faces. Returns true when it did (there may be more).
    async fn find_faces(&self) -> Result<bool> {
        if !self.config.enabled || !self.config.faces {
            return Ok(false);
        }
        let Some(model) = super::model_for(&self.config, &self.store, Task::Faces) else {
            self.fetch_builtin(Task::Faces);
            return Ok(false);
        };
        if super::onnx::library_path().is_none() {
            return Ok(false);
        }
        let waiting = crate::library::people::waiting(&self.jobs.db, 8).await?;
        if waiting.is_empty() {
            return Ok(false);
        }
        let (Some(finder), Some(recogniser)) = (
            model.file(self.store.dir(), Role::Main),
            model.file(self.store.dir(), Role::Second),
        ) else {
            bail!("the face model needs two files");
        };
        let threads = super::threads(&self.config);
        let finder = self.sessions.get(&finder, threads)?;
        let recogniser = self.sessions.get(&recogniser, threads)?;
        let mut known: Option<(String, crate::library::people::Known)> = None;
        for (user, asset) in waiting {
            let ctx = &self.jobs;
            let image = match self.working_picture(&user, &asset).await {
                Ok((image, _)) => image,
                Err(error) => {
                    tracing::debug!(%asset, error = %format!("{error:#}"), "no faces: photo unreadable");
                    crate::library::people::skip(&ctx.db, &asset, &model.id).await?;
                    continue;
                }
            };
            let (finder, recogniser) = (finder.clone(), recogniser.clone());
            let found = ctx
                .background
                .run(move || -> Result<Vec<super::faces::Face>> {
                    let rgb = image.to_rgb8();
                    let mut finder = finder.lock().map_err(|_| anyhow::anyhow!("model busy"))?;
                    let mut recogniser = recogniser
                        .lock()
                        .map_err(|_| anyhow::anyhow!("model busy"))?;
                    super::faces::faces(&mut finder, &mut recogniser, &rgb)
                })
                .await
                .context("the face model crashed")??;
            if known.as_ref().is_none_or(|(u, _)| *u != user) {
                known = Some((
                    user.clone(),
                    crate::library::people::Known::load(&ctx.db, &user).await?,
                ));
            }
            let (_, people) = known.as_mut().expect("loaded above");
            crate::library::people::store_faces(&ctx.db, people, &user, &asset, &model.id, &found)
                .await?;
        }
        Ok(true)
    }

    /// The small face and text models are built in: fetched once by themselves (not in test
    /// builds).
    pub(super) fn fetch_builtin(&self, task: Task) {
        if cfg!(debug_assertions) && std::env::var_os("HALDEN_FETCH_BUILTIN").is_none() {
            return;
        }
        if let Some(model) = super::catalog::MODELS
            .iter()
            .find(|m| m.builtin && m.task == task)
            && self.store.get(model.id).is_none()
            && !self.store.progress().contains_key(model.id)
        {
            let _ = self.store.start(super::store::Plan::from_catalog(model));
        }
    }

    /// A photo of the account, decoded and upright.
    async fn photo(&self, user: &str, asset: &str) -> Result<DynamicImage> {
        let ctx = &self.jobs;
        let original = assets::stored_file(&ctx.db, user, asset, "original")
            .await?
            .context("no original")?;
        let path = original
            .resolve(&ctx.library, &ctx.derived)
            .context("the original's path is invalid")?;
        let media = MediaType::from_mime(&original.mime).context("unknown file type")?;
        if media.kind != MediaKind::Photo {
            bail!("not a photo");
        }
        crate::jobs::thumbnail::decode(ctx, &path, media, None)
            .await
            .map_err(anyhow::Error::msg)
    }

    /// Editing by text with `halden-imagegen`; returns the id of the version it made.
    async fn edit_by_text(
        &self,
        claimed: &Claimed,
        params: &Params,
        model: &super::store::Installed,
    ) -> Result<Option<String>> {
        let program = super::prompt::program(self.config.imagegen.as_deref()).context(
            "halden-imagegen is not installed on the server (it comes with the release package)",
        )?;
        let prompt = params.prompt.as_deref().unwrap_or("").trim().to_owned();
        let image = self.photo(&claimed.user_id, &claimed.asset_id).await?;
        let original = image.to_rgb8();
        let size = super::prompt::working_size(original.width(), original.height());
        let ctx = &self.jobs;
        let input = ctx.scratch().join(format!("{}-in.png", claimed.id));
        let output = ctx.scratch().join(format!("{}-out.png", claimed.id));
        let small = image::imageops::resize(
            &original,
            size.0,
            size.1,
            image::imageops::FilterType::Triangle,
        );
        small.save(&input)?;
        let extra: Vec<&str> = super::catalog::find(&model.id)
            .map(|m| m.args.to_vec())
            .filter(|args| !args.is_empty())
            .unwrap_or_else(|| {
                vec![
                    "--steps",
                    "20",
                    "--cfg-scale",
                    "4.0",
                    "--sampling-method",
                    "euler",
                ]
            });
        let args = super::prompt::arguments(
            model,
            self.store.dir(),
            &extra,
            &input,
            &output,
            &prompt,
            size,
            super::threads(&self.config),
        )?;
        self.set_progress(&claimed.id, 0.1).await;
        let timeout =
            Duration::from_secs(u64::from(self.config.prompt_timeout_minutes.max(1)) * 60);
        let ran = ctx
            .tools
            .run("halden-imagegen", &program, &args, timeout)
            .await;
        let _ = std::fs::remove_file(&input);
        if let Err(error) = ran {
            let _ = std::fs::remove_file(&output);
            bail!("the model could not edit the photo: {error}");
        }
        let result = image::open(&output).context("the model gave no picture back");
        let _ = std::fs::remove_file(&output);
        let result = result?.to_rgba8();
        self.set_progress(&claimed.id, 0.85).await;
        if !self.still_wanted(&claimed.id).await {
            return Ok(None);
        }
        let limit = match &params.mask {
            Some(text) => Some(decode_mask(text, original.width(), original.height())?),
            None => None,
        };
        let made = ctx
            .background
            .run(move || -> Result<(Vec<u8>, &'static str, u32, u32)> {
                match super::prompt::merge(&original, &result, limit.as_ref()) {
                    super::prompt::MergedEdit::Transparent(rgba) => {
                        encode(DynamicImage::ImageRgba8(rgba), image::ImageFormat::Png)
                    }
                    super::prompt::MergedEdit::Whole(rgb)
                    | super::prompt::MergedEdit::Parts { image: rgb, .. } => {
                        encode(DynamicImage::ImageRgb8(rgb), image::ImageFormat::Jpeg)
                    }
                }
            })
            .await
            .context("putting the edit together crashed")??;
        let (data, mime, width, height) = made;
        let version = versions::add(
            &ctx.db,
            &ctx.derived,
            &claimed.user_id,
            &claimed.asset_id,
            NewVersion {
                kind: VersionKind::Prompt,
                prompt: Some(&prompt),
                model: &model.id,
                mime,
                data,
                width,
                height,
            },
        )
        .await?;
        Ok(version.map(|v| v.id))
    }

    async fn claim(&self) -> Result<Option<Claimed>, sqlx::Error> {
        sqlx::query_as(
            "UPDATE ai_tasks SET state = 'running', updated_at = ?1 \
             WHERE id = (SELECT id FROM ai_tasks WHERE state = 'queued' \
                         ORDER BY created_at, id LIMIT 1) \
             RETURNING id, user_id, asset_id, task, params_json",
        )
        .bind(now_ms())
        .fetch_optional(self.jobs.db.write())
        .await
    }

    async fn still_wanted(&self, id: &str) -> bool {
        let state: Option<(String,)> = sqlx::query_as("SELECT state FROM ai_tasks WHERE id = ?")
            .bind(id)
            .fetch_optional(self.jobs.db.read())
            .await
            .ok()
            .flatten();
        state.is_some_and(|(state,)| state == "running")
    }

    async fn set_progress(&self, id: &str, progress: f64) {
        let _ = sqlx::query("UPDATE ai_tasks SET progress = ? WHERE id = ? AND state = 'running'")
            .bind(progress)
            .bind(id)
            .execute(self.jobs.db.write())
            .await;
    }

    /// Does one task; returns the id of the version it made.
    async fn work(&self, claimed: &Claimed) -> Result<Option<String>> {
        let task = Task::parse(&claimed.task).context("unknown task")?;
        let params: Params = serde_json::from_str(&claimed.params_json)?;
        let model = super::model_for(&self.config, &self.store, task)
            .context("no model is installed for this; install one in Settings › Photo Editing")?;
        if task == Task::Prompt {
            return self.edit_by_text(claimed, &params, &model).await;
        }
        if model.format == Format::Gguf {
            bail!("this model is for editing by text");
        }
        let model_file = model
            .file(self.store.dir(), Role::Main)
            .context("the model has no main file")?;

        let ctx = &self.jobs;
        let original =
            assets::stored_file(&ctx.db, &claimed.user_id, &claimed.asset_id, "original")
                .await?
                .context("the photo has no original on the server yet")?;
        let path = original
            .resolve(&ctx.library, &ctx.derived)
            .context("the original's path is invalid")?;
        let media = MediaType::from_mime(&original.mime).context("unknown file type")?;
        if media.kind != MediaKind::Photo {
            bail!("only photos can be edited this way");
        }
        let image = crate::jobs::thumbnail::decode(ctx, &path, media, None)
            .await
            .map_err(anyhow::Error::msg)?;
        self.set_progress(&claimed.id, 0.2).await;
        let mask = match &params.mask {
            Some(text) => Some(decode_mask(text, image.width(), image.height())?),
            None => None,
        };

        let threads = super::threads(&self.config);
        let session = self.sessions.get(&model_file, threads)?;
        let backdrop = params.backdrop.unwrap_or(Backdrop::Transparent);
        let made = ctx
            .background
            .run(move || -> Result<(Vec<u8>, &'static str, u32, u32)> {
                let rgb: RgbImage = image.to_rgb8();
                let mut session = session.lock().map_err(|_| anyhow::anyhow!("model busy"))?;
                match task {
                    Task::Background => {
                        let subject = edit::subject_mask(&mut session, &rgb)?;
                        let out = edit::cut_out(&rgb, &subject, backdrop);
                        if backdrop == Backdrop::Transparent {
                            encode(DynamicImage::ImageRgba8(out), image::ImageFormat::Png)
                        } else {
                            let rgb = DynamicImage::ImageRgba8(out).to_rgb8();
                            encode(DynamicImage::ImageRgb8(rgb), image::ImageFormat::Jpeg)
                        }
                    }
                    Task::Erase => {
                        let mask = mask.context("erasing needs a mask")?;
                        let out = edit::erase(&mut session, &rgb, &mask)?;
                        encode(DynamicImage::ImageRgb8(out), image::ImageFormat::Jpeg)
                    }
                    Task::Prompt | Task::Faces | Task::Search | Task::Text => {
                        bail!("not an edit")
                    }
                }
            })
            .await
            .context("the model crashed")??;
        self.set_progress(&claimed.id, 0.9).await;
        if !self.still_wanted(&claimed.id).await {
            return Ok(None);
        }
        let (data, mime, width, height) = made;
        let kind = match task {
            Task::Background => VersionKind::Background,
            Task::Erase => VersionKind::Erase,
            Task::Prompt | Task::Faces | Task::Search | Task::Text => VersionKind::Prompt,
        };
        let version = versions::add(
            &ctx.db,
            &ctx.derived,
            &claimed.user_id,
            &claimed.asset_id,
            NewVersion {
                kind,
                prompt: params.prompt.as_deref(),
                model: &model.id,
                mime,
                data,
                width,
                height,
            },
        )
        .await?;
        Ok(version.map(|v| v.id))
    }
}

/// The painted mask, stretched over the photo; white (or opaque) is "change this".
fn decode_mask(text: &str, width: u32, height: u32) -> Result<GrayImage> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(text)?;
    let mask = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)?;
    let gray = if mask.color().has_alpha() {
        let rgba = mask.to_rgba8();
        GrayImage::from_fn(rgba.width(), rgba.height(), |x, y| {
            let p = rgba.get_pixel(x, y);
            image::Luma([((u16::from(p[0]).max(u16::from(p[1])).max(u16::from(p[2]))
                * u16::from(p[3]))
                / 255) as u8])
        })
    } else {
        mask.to_luma8()
    };
    Ok(image::imageops::resize(
        &gray,
        width,
        height,
        image::imageops::FilterType::Triangle,
    ))
}

fn encode(
    image: DynamicImage,
    format: image::ImageFormat,
) -> Result<(Vec<u8>, &'static str, u32, u32)> {
    let (width, height) = (image.width(), image.height());
    let mut out = std::io::Cursor::new(Vec::new());
    let mime = match format {
        image::ImageFormat::Png => {
            image.write_to(&mut out, format)?;
            "image/png"
        }
        _ => {
            let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 92);
            image.write_with_encoder(encoder)?;
            "image/jpeg"
        }
    };
    Ok((out.into_inner(), mime, width, height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> String {
        let mut out = std::io::Cursor::new(Vec::new());
        image::GrayImage::from_pixel(width, height, image::Luma([255]))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        base64::engine::general_purpose::STANDARD.encode(out.into_inner())
    }

    #[test]
    fn params_are_checked_per_task() {
        assert!(Params::default().check(Task::Background).is_ok());
        assert!(Params::default().check(Task::Erase).is_err());
        assert!(
            Params {
                mask: Some(png(4, 4)),
                ..Params::default()
            }
            .check(Task::Erase)
            .is_ok()
        );
        assert!(
            Params {
                mask: Some("nope".into()),
                ..Params::default()
            }
            .check(Task::Erase)
            .is_err()
        );
        assert!(
            Params {
                mask: Some(base64::engine::general_purpose::STANDARD.encode(b"GIF89a")),
                ..Params::default()
            }
            .check(Task::Erase)
            .is_err()
        );
        assert!(Params::default().check(Task::Prompt).is_err());
        assert!(
            Params {
                prompt: Some("make her dress yellow".into()),
                ..Params::default()
            }
            .check(Task::Prompt)
            .is_ok()
        );
        assert!(
            Params {
                prompt: Some("x".repeat(MAX_PROMPT + 1)),
                ..Params::default()
            }
            .check(Task::Prompt)
            .is_err()
        );
        assert!(Params::default().check(Task::Faces).is_err());
    }

    #[test]
    fn masks_are_stretched_over_the_photo() {
        let mask = decode_mask(&png(10, 5), 400, 200).unwrap();
        assert_eq!(mask.dimensions(), (400, 200));
        assert_eq!(mask.get_pixel(200, 100)[0], 255);
    }
}
