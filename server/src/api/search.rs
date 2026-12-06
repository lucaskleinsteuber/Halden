//! Search: `POST /search` finds photos by plain words, the text in them and filters;
//! `GET /search/status` says how far making the library searchable has come.

use axum::{Json, extract::State};
use serde::Serialize;

use super::{ApiError, ApiJson, AppState, Auth};
use crate::{
    ai::analysis,
    library::search::{self, Found, Query},
};

/// `POST /search`.
pub async fn search(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(query): ApiJson<Query>,
) -> Result<Json<Found>, ApiError> {
    query.check().map_err(ApiError::validation)?;
    let vector = match query.words() {
        Some(words) => {
            let (config, store, sessions) = (
                state.config().ai.clone(),
                state.ai_store().clone(),
                state.sessions().clone(),
            );
            tokio::task::spawn_blocking(move || {
                analysis::embed_words(&config, &store, &sessions, &words)
            })
            .await
            .map_err(|_| ApiError::internal())?
            .map_err(|error| {
                tracing::warn!(error = %format!("{error:#}"), "turning a search into a vector failed");
                ApiError::internal()
            })?
        }
        None => None,
    };
    let vector = vector.as_ref().map(|(model, vector)| {
        (
            model.as_str(),
            vector.as_slice(),
            analysis::min_score(model),
        )
    });
    let found = search::run(
        state.db(),
        state.search_index(),
        &auth.user.id,
        &query,
        vector,
    )
    .await?;
    Ok(Json(found))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Search in plain words works (a search model is installed and search is on).
    pub enabled: bool,
    /// The text in photos is read.
    pub text: bool,
    pub model: Option<String>,
    pub text_model: Option<String>,
    #[serde(flatten)]
    pub progress: analysis::Progress,
    /// About how long until every photo is searchable, if known.
    pub eta_seconds: Option<u64>,
}

/// `GET /search/status`.
pub async fn status(State(state): State<AppState>, auth: Auth) -> Result<Json<Status>, ApiError> {
    let config = &state.config().ai;
    let model = analysis::search_model(config, state.ai_store());
    let text_model = analysis::text_model(config, state.ai_store());
    let progress = analysis::progress(
        state.db(),
        &auth.user.id,
        model.as_deref(),
        text_model.as_deref(),
    )
    .await?;
    let remaining = match (&model, &text_model) {
        (Some(_), Some(_)) => {
            (progress.total - progress.searchable).max(progress.total - progress.text_done)
        }
        (Some(_), None) => progress.total - progress.searchable,
        (None, Some(_)) => progress.total - progress.text_done,
        (None, None) => 0,
    }
    .max(0);
    let eta_seconds = state
        .search_index()
        .pace()
        .map(|each| (each * remaining as f64).round() as u64)
        .or((remaining == 0).then_some(0));
    Ok(Json(Status {
        enabled: model.is_some(),
        text: text_model.is_some(),
        model,
        text_model,
        progress,
        eta_seconds,
    }))
}
