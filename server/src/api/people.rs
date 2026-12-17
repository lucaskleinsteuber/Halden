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
use crate::{
    ai::faces::Face,
    library::people::{self, MAX_NAME},
};

/// The face model devices use (the server's built-in one).
const FACE_MODEL: &str = "yunet-sface";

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

/// `GET /faces/waiting?limit=`: photos a device may look at for faces.
pub async fn waiting(
    State(state): State<AppState>,
    auth: Auth,
    ApiQuery(query): ApiQuery<WaitingQuery>,
) -> Result<Json<Value>, ApiError> {
    let ai = &state.config().ai;
    let enabled = ai.enabled && ai.faces;
    let (assets, remaining) = if enabled {
        let limit = query.limit.unwrap_or(100).clamp(1, 500);
        people::waiting_for_device(state.db(), &auth.user.id, limit).await?
    } else {
        (Vec::new(), 0)
    };
    Ok(Json(json!({
        "enabled": enabled, "model": FACE_MODEL, "assets": assets, "remaining": remaining
    })))
}

#[derive(Deserialize)]
pub struct WaitingQuery {
    limit: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FoundFace {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    score: f32,
    /// 128 numbers, what the face looks like.
    embedding: Vec<f32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Found {
    /// The model that found them; the numbers of different models can't be compared.
    model: String,
    faces: Vec<FoundFace>,
}

/// `PUT /assets/{id}/faces`: what a device found in a photo.
pub async fn found(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<Found>,
) -> Result<StatusCode, ApiError> {
    let fraction = |v: f32| (0.0..=1.0).contains(&v);
    let fine = body.model == FACE_MODEL
        && body.faces.len() <= 200
        && body.faces.iter().all(|f| {
            [f.x, f.y, f.width, f.height, f.score]
                .into_iter()
                .all(fraction)
                && f.embedding.len() == 128
                && f.embedding.iter().all(|v| v.is_finite())
        });
    if !fine {
        return Err(ApiError::validation("Not the faces of a photo."));
    }
    let faces: Vec<Face> = body
        .faces
        .into_iter()
        .map(|f| {
            let norm = f.embedding.iter().map(|v| v * v).sum::<f32>().sqrt();
            Face {
                x: f.x,
                y: f.y,
                width: f.width,
                height: f.height,
                score: f.score,
                landmarks: [(0.0, 0.0); 5],
                embedding: f
                    .embedding
                    .iter()
                    .map(|v| v / norm.max(f32::EPSILON))
                    .collect(),
            }
        })
        .collect();
    if !people::store_from_device(
        state.db(),
        &auth.user.id,
        &id.to_lowercase(),
        FACE_MODEL,
        &faces,
    )
    .await?
    {
        return Err(ApiError::not_found());
    }
    Ok(StatusCode::NO_CONTENT)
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
