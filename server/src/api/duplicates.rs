//! Duplicates and similar photos: `GET /duplicates?kind=` lists the groups,
//! `GET /duplicates/summary` counts them, `POST /duplicates/merge` merges groups into the photo
//! kept, `POST /duplicates/dismiss` sets photos apart, `POST /similar/resolve` keeps some photos of
//! a series and deletes the rest.

use axum::{
    Json,
    extract::{Query, State},
};
use serde::{Deserialize, Serialize};

use super::{ApiError, ApiJson, AppState, Auth};
use crate::{
    ai::analysis,
    library::duplicates::{
        Group, Kind, Summary, groups,
        merge::{self, MergeGroup, Resolve},
    },
};

/// Groups merged in one request at most ("Merge All").
const MOST_GROUPS: usize = 500;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListQuery {
    #[serde(default = "duplicate")]
    kind: Kind,
}

fn duplicate() -> Kind {
    Kind::Duplicate
}

#[derive(Serialize)]
pub struct Groups {
    groups: Vec<Group>,
}

/// The search model in use, if any (series are found by its vectors).
fn search_model(state: &AppState) -> Option<String> {
    analysis::search_model(&state.config().ai, state.ai_store())
}

/// `GET /duplicates?kind=duplicate|similar`.
pub async fn list(
    State(state): State<AppState>,
    auth: Auth,
    Query(query): Query<ListQuery>,
) -> Result<Json<Groups>, ApiError> {
    if !state.config().library.find_duplicates {
        return Ok(Json(Groups { groups: Vec::new() }));
    }
    let groups = match query.kind {
        Kind::Duplicate => groups::duplicates(state.db(), &auth.user.id).await?,
        Kind::Similar => {
            let model = search_model(&state);
            groups::similar(
                state.db(),
                state.search_index(),
                &auth.user.id,
                model.as_deref(),
            )
            .await?
        }
    };
    Ok(Json(Groups { groups }))
}

/// `GET /duplicates/summary`.
pub async fn summary(State(state): State<AppState>, auth: Auth) -> Result<Json<Summary>, ApiError> {
    let model = search_model(&state);
    Ok(Json(
        groups::summary(
            state.db(),
            state.search_index(),
            &auth.user.id,
            model.as_deref(),
            state.config().library.find_duplicates,
        )
        .await?,
    ))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MergeBody {
    groups: Vec<MergeGroup>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Merged {
    /// Groups merged.
    merged: usize,
    /// The copies now in the trash.
    trashed: Vec<String>,
    /// Groups left as they were (their photos are no longer duplicates of each other, or one is
    /// gone): the photo that was to be kept.
    skipped: Vec<String>,
}

/// `POST /duplicates/merge`: each group in one go.
pub async fn merge(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(body): ApiJson<MergeBody>,
) -> Result<Json<Merged>, ApiError> {
    if body.groups.is_empty() || body.groups.len() > MOST_GROUPS {
        return Err(ApiError::validation(format!(
            "Send 1 to {MOST_GROUPS} groups."
        )));
    }
    for group in &body.groups {
        group.check().map_err(ApiError::validation)?;
    }
    let mut merged = Merged {
        merged: 0,
        trashed: Vec::new(),
        skipped: Vec::new(),
    };
    for group in &body.groups {
        match merge::merge(state.db(), &auth.user.id, Some(&auth.device.id), group).await? {
            Some(trashed) => {
                merged.merged += 1;
                merged.trashed.extend(trashed);
            }
            None => merged.skipped.push(group.keep.clone()),
        }
    }
    Ok(Json(merged))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DismissBody {
    ids: Vec<String>,
    #[serde(default = "duplicate")]
    kind: Kind,
}

#[derive(Serialize)]
pub struct Dismissed {
    pairs: u64,
}

/// `POST /duplicates/dismiss`: "Not Duplicates" (or not a series).
pub async fn dismiss(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(body): ApiJson<DismissBody>,
) -> Result<Json<Dismissed>, ApiError> {
    if body.ids.len() < 2 || body.ids.len() > merge::MOST_PHOTOS {
        return Err(ApiError::validation(format!(
            "Send 2 to {} photos.",
            merge::MOST_PHOTOS
        )));
    }
    let pairs = merge::dismiss(state.db(), &auth.user.id, &body.ids, body.kind).await?;
    Ok(Json(Dismissed { pairs }))
}

#[derive(Serialize)]
pub struct Resolved {
    trashed: u64,
}

/// `POST /similar/resolve`: keep some photos of a series, move the rest to the trash.
pub async fn resolve(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(body): ApiJson<Resolve>,
) -> Result<Json<Resolved>, ApiError> {
    body.check().map_err(ApiError::validation)?;
    match merge::resolve(state.db(), &auth.user.id, Some(&auth.device.id), &body).await? {
        Some(trashed) => Ok(Json(Resolved { trashed })),
        None => Err(ApiError::not_found()),
    }
}
