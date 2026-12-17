//! The background loop next to the other jobs, on the lowest-priority threads: finding faces,
//! and (see `analysis` and `looks`) making photos searchable and finding duplicates.

use std::{sync::Arc, time::Duration};

use anyhow::{Context, Result, bail};
use tokio::sync::Notify;

use super::{
    catalog::{Role, Task},
    onnx::Sessions,
    store::Store,
};
use crate::{config::AiConfig, jobs::JobContext};

const IDLE_CHECK: Duration = Duration::from_secs(30);
/// Models that have not run for this long are closed again, so their memory is free.
const CLOSE_MODELS_AFTER: Duration = Duration::from_secs(15 * 60);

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
    /// When all photos are searched for copies again each day (`[library]
    /// duplicate_scan_time`).
    pub scan_time: String,
    /// Fingerprints and pictures for the duplicate check, in memory while it works.
    pub looks: super::looks::LookCache,
}

impl Runner {
    /// Looks at photos in the background until the server stops.
    pub async fn run(self: Arc<Self>, wake: Arc<Notify>) {
        loop {
            // Faces and search, a few photos at a time.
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
                    tracing::warn!(error = %format!("{error:#}"), "making photos searchable failed");
                    false
                }
            };
            if faces || searchable {
                continue;
            }
            // Only when nothing new is waiting.
            let scanned = match self.daily_scan().await {
                Ok(did) => did,
                Err(error) => {
                    tracing::warn!(error = %format!("{error:#}"), "looking for duplicates failed");
                    false
                }
            };
            if scanned {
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
}
