//! Folders for albums: `GET/POST /album-folders`, `GET/PATCH/DELETE /album-folders/{id}`.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{ApiError, ApiJson, AppState, Auth, library::present};
use crate::library::{
    albums,
    folders::{self, Folder, FolderChange, FolderError},
};

fn folder_id(text: &str) -> Result<String, ApiError> {
    Uuid::parse_str(text.trim())
        .map(|id| id.to_string())
        .map_err(|_| ApiError::validation("The folder id must be a UUID."))
}

fn clean_name(name: &str) -> Result<String, ApiError> {
    // Same rules as album names.
    albums::clean_name(name)
        .map_err(|message| ApiError::validation(message.replace("album", "folder")))
}

impl From<FolderError> for ApiError {
    fn from(error: FolderError) -> Self {
        match error {
            FolderError::NotFound => ApiError::not_found(),
            FolderError::Taken => ApiError::conflict("This folder id is taken."),
            FolderError::BadParent => ApiError::validation(
                "The folder can't go there: it doesn't exist, or it is this folder or one inside it.",
            ),
            FolderError::TooDeep => ApiError::validation(format!(
                "Folders go at most {} levels deep.",
                folders::MAX_DEPTH
            )),
        }
    }
}

/// A live folder of the account, if there is one with this id.
pub(super) async fn live(
    state: &AppState,
    auth: &Auth,
    id: &str,
) -> Result<Option<Folder>, ApiError> {
    Ok(folders::get(state.db(), &auth.user.id, id)
        .await?
        .filter(|folder| folder.deleted_at.is_none()))
}

#[derive(Serialize)]
pub struct FolderList {
    folders: Vec<Folder>,
}

/// `GET /album-folders`.
pub async fn list(State(state): State<AppState>, auth: Auth) -> Result<Json<FolderList>, ApiError> {
    Ok(Json(FolderList {
        folders: folders::list(state.db(), &auth.user.id).await?,
    }))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewFolder {
    id: Option<String>,
    name: String,
    parent_id: Option<String>,
}

/// `POST /album-folders`: `201` with the new folder, `200` when it was there already.
pub async fn create(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(body): ApiJson<NewFolder>,
) -> Result<(StatusCode, Json<Folder>), ApiError> {
    let id = match &body.id {
        Some(id) => folder_id(id)?,
        None => Uuid::new_v4().to_string(),
    };
    let name = clean_name(&body.name)?;
    let parent = body.parent_id.as_deref().map(folder_id).transpose()?;
    match folders::create(state.db(), &auth.user.id, &id, &name, parent.as_deref()).await? {
        Ok((folder, true)) => Ok((StatusCode::CREATED, Json(folder))),
        Ok((folder, false)) => Ok((StatusCode::OK, Json(folder))),
        Err(error) => Err(error.into()),
    }
}

/// `GET /album-folders/{id}`.
pub async fn get(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<Json<Folder>, ApiError> {
    live(&state, &auth, &folder_id(&id)?)
        .await?
        .map(Json)
        .ok_or_else(ApiError::not_found)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FolderChangeBody {
    name: Option<String>,
    #[serde(default, deserialize_with = "present")]
    parent_id: Option<Option<String>>,
    sort_order: Option<i64>,
}

/// `PATCH /album-folders/{id}`: name, the folder it is in (`null`: the top), place in the list.
pub async fn change(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<FolderChangeBody>,
) -> Result<Json<Folder>, ApiError> {
    let change = FolderChange {
        name: body.name.as_deref().map(clean_name).transpose()?,
        parent_id: body
            .parent_id
            .map(|parent| parent.as_deref().map(folder_id).transpose())
            .transpose()?,
        sort_order: body.sort_order,
    };
    Ok(Json(
        folders::change(state.db(), &auth.user.id, &folder_id(&id)?, &change).await??,
    ))
}

/// `DELETE /album-folders/{id}`: the folder goes; what was in it moves up one level.
pub async fn delete(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if folders::delete(state.db(), &auth.user.id, &folder_id(&id)?).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}
