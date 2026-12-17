//! `GET /text/waiting` lists photos no device has read the text of yet;
//! `PUT /assets/{id}/text` keeps what a device read.

use axum::{
    Json,
    extract::{Path, Query, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};

use super::{ApiError, ApiJson, AppState, Auth};
use crate::{
    ai::ocr::Line,
    library::device_text::{self, MOST_LETTERS, MOST_LINES},
};

#[derive(Deserialize)]
pub struct WaitingQuery {
    limit: Option<i64>,
}

#[derive(Serialize)]
pub struct Waiting {
    /// Text search is on (`ai.enabled` and `ai.text`); off: nothing is wanted.
    enabled: bool,
    assets: Vec<String>,
    remaining: i64,
}

/// `GET /text/waiting?limit=`.
pub async fn waiting(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<WaitingQuery>,
) -> Result<Json<Waiting>, ApiError> {
    let ai = &state.config().ai;
    if !(ai.enabled && ai.text) {
        return Ok(Json(Waiting {
            enabled: false,
            assets: Vec::new(),
            remaining: 0,
        }));
    }
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let (assets, remaining) = device_text::waiting(state.db(), &auth.user.id, limit).await?;
    Ok(Json(Waiting {
        enabled: true,
        assets,
        remaining,
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Read {
    /// What read it, e.g. `apple-vision-3`.
    reader: String,
    lines: Vec<Line>,
}

/// `PUT /assets/{id}/text`.
pub async fn put(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(read): ApiJson<Read>,
) -> Result<StatusCode, ApiError> {
    let name_ok = !read.reader.is_empty()
        && read.reader.len() <= 40
        && read
            .reader
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.');
    let fraction = |v: f32| (-0.01..=1.01).contains(&v);
    let lines_ok = read.lines.len() <= MOST_LINES
        && read.lines.iter().all(|line| {
            !line.text.is_empty()
                && line.text.chars().count() <= MOST_LETTERS
                && (0.0..=1.0).contains(&line.score)
                && line
                    .corners
                    .iter()
                    .all(|&(x, y)| fraction(x) && fraction(y))
        });
    if !name_ok || !lines_ok {
        return Err(ApiError::validation("Not a text read from a photo."));
    }
    if !device_text::store(state.db(), &auth.user.id, &id, &read.reader, &read.lines).await? {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
}
