//! People found in the photos: `GET /people`, `GET/PATCH /people/{id}`,
//! `POST /people/{id}/merge`, `GET /assets/{id}/faces`, `PUT /faces/{id}`, `POST /faces`.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::Deserialize;
use serde_json::{Value, json};

use super::{ApiError, ApiJson, ApiQuery, AppState, Auth, library::present};
use crate::library::people::{self, MAX_NAME};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ListQuery {
    #[serde(default)]
    hidden: bool,
}

/// `GET /people?hidden=true`.
pub async fn list(
    State(state): State<AppState>,
    auth: Auth,
    ApiQuery(query): ApiQuery<ListQuery>,
) -> Result<Json<Value>, ApiError> {
    let people = people::list(state.db(), &auth.user.id, query.hidden).await?;
    Ok(Json(json!({ "people": people })))
}

/// `GET /people/{id}`: the person's photos, newest first.
pub async fn photos(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    if !people::exists(state.db(), &auth.user.id, &id).await? {
        return Err(ApiError::not_found());
    }
    let ids = people::photos(state.db(), &auth.user.id, &id).await?;
    Ok(Json(json!({ "id": id, "assetIds": ids })))
}

fn clean_name(name: Option<String>) -> Result<Option<String>, ApiError> {
    let name = name.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty());
    if name.as_ref().is_some_and(|n| n.chars().count() > MAX_NAME) {
        return Err(ApiError::validation(format!(
            "Names may have at most {MAX_NAME} characters."
        )));
    }
    Ok(name)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonChange {
    #[serde(default, deserialize_with = "present")]
    name: Option<Option<String>>,
    hidden: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    cover_face_id: Option<Option<String>>,
}

/// `PATCH /people/{id}` `{"name", "hidden", "coverFaceId"}`.
pub async fn change(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<PersonChange>,
) -> Result<StatusCode, ApiError> {
    let name = body.name.map(clean_name).transpose()?;
    if people::change(
        state.db(),
        &auth.user.id,
        &id,
        name,
        body.hidden,
        body.cover_face_id,
    )
    .await?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Merge {
    /// The people who are really this one.
    from: Vec<String>,
}

/// `POST /people/{id}/merge` `{"from": [...]}`.
pub async fn merge(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<Merge>,
) -> Result<StatusCode, ApiError> {
    if body.from.len() > 100 {
        return Err(ApiError::validation("At most 100 people at once."));
    }
    if people::merge(state.db(), &auth.user.id, &id, &body.from).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}

/// `GET /assets/{id}/faces`.
pub async fn faces(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let faces = people::faces_in(state.db(), &auth.user.id, &id.to_lowercase()).await?;
    Ok(Json(json!({ "faces": faces })))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Assign {
    /// Who it is; `null`: "this is not who it was given to".
    person_id: Option<String>,
}

/// `PUT /faces/{id}` `{"personId": "…" | null}`.
pub async fn assign(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<Assign>,
) -> Result<StatusCode, ApiError> {
    if people::assign(state.db(), &auth.user.id, &id, body.person_id.as_deref()).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewFace {
    asset_id: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    person_id: Option<String>,
    /// A new person with this name, when `personId` is not given.
    name: Option<String>,
}

/// `POST /faces`: a face the finder missed, marked by hand. `201` with the face.
pub async fn add(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(body): ApiJson<NewFace>,
) -> Result<(StatusCode, Json<people::FaceSpot>), ApiError> {
    let inside = |v: f64| (0.0..=1.0).contains(&v);
    if !(inside(body.x)
        && inside(body.y)
        && body.width > 0.0
        && body.height > 0.0
        && inside(body.x + body.width)
        && inside(body.y + body.height))
    {
        return Err(ApiError::validation(
            "The face must lie inside the photo (fractions 0–1).",
        ));
    }
    let name = clean_name(body.name)?;
    people::add_by_hand(
        state.db(),
        &auth.user.id,
        &body.asset_id.to_lowercase(),
        (body.x, body.y, body.width, body.height),
        body.person_id.as_deref(),
        name.as_deref(),
    )
    .await?
    .map(|face| (StatusCode::CREATED, Json(face)))
    .ok_or_else(ApiError::not_found)
}
