//! Models for photo editing and face finding: what is suggested, what fits this server, what
//! is installed. Everyone may see which tasks the server can do; only owners install or remove.

use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use serde::{Deserialize, Serialize};

use super::{ApiError, ApiJson, AppState, Auth};
use crate::ai::{
    self,
    catalog::{self, Format, Role, Task},
    hardware::{Fit, Hardware},
    store::{Installed, Plan, Progress},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggested {
    #[serde(flatten)]
    model: catalog::Model,
    bytes: u64,
    fit: Fit,
    installed: bool,
    progress: Option<Progress>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskState {
    task: Task,
    /// The model the task runs with, if one is installed.
    model_id: Option<String>,
    model_name: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    enabled: bool,
    tasks: Vec<TaskState>,
    /// The rest only for owners.
    #[serde(skip_serializing_if = "Option::is_none")]
    hardware: Option<Hardware>,
    #[serde(skip_serializing_if = "Option::is_none")]
    used_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    free_bytes: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    suggested: Option<Vec<Suggested>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    custom: Option<Vec<Custom>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Custom {
    #[serde(flatten)]
    installed: Installed,
    bytes: u64,
}

pub async fn overview(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<Json<Overview>, ApiError> {
    let config = &state.config().ai;
    let store = state.ai_store();
    let tasks = Task::ALL
        .into_iter()
        .map(|task| {
            let model = ai::model_for(config, store, task);
            TaskState {
                task,
                model_id: model.as_ref().map(|m| m.id.clone()),
                model_name: model.map(|m| m.name),
            }
        })
        .collect();
    let mut overview = Overview {
        enabled: config.enabled,
        tasks,
        hardware: None,
        used_bytes: None,
        free_bytes: None,
        suggested: None,
        custom: None,
    };
    if auth.user.is_owner() {
        let hardware = state.hardware().clone();
        let progress = store.progress();
        let installed = store.installed();
        overview.suggested = Some(
            catalog::MODELS
                .iter()
                .map(|model| Suggested {
                    model: *model,
                    bytes: model.bytes(),
                    fit: hardware.fit(model),
                    installed: installed.iter().any(|i| i.id == model.id),
                    progress: progress.get(model.id).cloned(),
                })
                .collect(),
        );
        overview.custom = Some(
            installed
                .into_iter()
                .filter(|i| i.custom)
                .map(|installed| Custom {
                    bytes: installed.bytes(),
                    installed,
                })
                .collect(),
        );
        overview.used_bytes = Some(store.used_bytes());
        overview.free_bytes = fs4::available_space(store.dir())
            .or_else(|_| fs4::available_space(&state.config().storage.data_dir))
            .ok();
        overview.hardware = Some(hardware);
    }
    Ok(Json(overview))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallRequest {
    id: String,
}

/// Starts downloading a suggested model.
pub async fn install(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(request): ApiJson<InstallRequest>,
) -> Result<StatusCode, ApiError> {
    auth.require_owner()?;
    let model = catalog::find(&request.id).ok_or_else(ApiError::not_found)?;
    state
        .ai_store()
        .start(Plan::from_catalog(model))
        .map_err(|error| ApiError::conflict(format!("{error:#}")))?;
    Ok(StatusCode::ACCEPTED)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomFile {
    role: Role,
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomRequest {
    task: Task,
    name: String,
    format: Format,
    files: Vec<CustomFile>,
}

/// Adds the owner's own model from its download addresses.
pub async fn add_custom(
    State(state): State<AppState>,
    auth: Auth,
    ApiJson(request): ApiJson<CustomRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), ApiError> {
    auth.require_owner()?;
    let plan = Plan::custom(
        request.task,
        &request.name,
        request.format,
        request.files.into_iter().map(|f| (f.role, f.url)).collect(),
    )
    .map_err(|error| ApiError::validation(format!("{error:#}")))?;
    let id = plan.id.clone();
    state
        .ai_store()
        .start(plan)
        .map_err(|error| ApiError::conflict(format!("{error:#}")))?;
    Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "id": id }))))
}

/// Stops a download; what came stays, so installing again goes on from there.
pub async fn cancel(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    auth.require_owner()?;
    state.ai_store().cancel(&id);
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    auth.require_owner()?;
    match state.ai_store().remove(&id) {
        Ok(true) => Ok(StatusCode::NO_CONTENT),
        Ok(false) => Err(ApiError::not_found()),
        Err(error) => {
            tracing::error!(%error, "could not remove a model");
            Err(ApiError::internal())
        }
    }
}
