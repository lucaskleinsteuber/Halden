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
    /// ONNX Runtime is there (the small models need it).
    runtime_installed: bool,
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
    let runtime = ai::onnx::library_path().is_some();
    let tasks = Task::ALL
        .into_iter()
        .map(|task| {
            // A model that can't run here doesn't count.
            let model = ai::model_for(config, store, task)
                .filter(|m| runtime || m.format != catalog::Format::Onnx);
            TaskState {
                task,
                model_id: model.as_ref().map(|m| m.id.clone()),
                model_name: model.map(|m| m.name),
            }
        })
        .collect();
    let mut overview = Overview {
        enabled: config.enabled,
        runtime_installed: runtime,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditRequest {
    task: Task,
    #[serde(flatten)]
    params: crate::ai::tasks::Params,
}

/// `POST /assets/{id}/ai`: edits a photo with a model in the background; `202` with the task.
pub async fn edit(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<EditRequest>,
) -> Result<(StatusCode, Json<crate::ai::tasks::AiTask>), ApiError> {
    if !state.config().ai.enabled {
        return Err(ApiError::conflict(
            "Photo editing with models is turned off on this server.",
        ));
    }
    request
        .params
        .check(request.task)
        .map_err(ApiError::validation)?;
    let model = ai::model_for(&state.config().ai, state.ai_store(), request.task);
    if model.as_ref().is_some_and(|m| m.format == Format::Onnx)
        && ai::onnx::library_path().is_none()
    {
        return Err(ApiError::conflict(
            "ONNX Runtime is missing on the server; reinstall or update Halden to get it.",
        ));
    }
    if model.is_none() {
        return Err(ApiError::conflict(
            "No model is installed for this. An owner can install one in Settings › Photo Editing.",
        ));
    }
    let id = id.to_lowercase();
    match crate::ai::tasks::enqueue(
        state.db(),
        &auth.user.id,
        &id,
        request.task,
        &request.params,
    )
    .await
    .map_err(|error| {
        tracing::error!(%error, "could not queue an editing task");
        ApiError::internal()
    })? {
        Ok(task) => {
            state.wake_workers();
            Ok((StatusCode::ACCEPTED, Json(task)))
        }
        Err(message) if message == "not found" => Err(ApiError::not_found()),
        Err(message) => Err(ApiError::validation(message)),
    }
}

/// `GET /ai/tasks`: the account's editing tasks of the last week.
pub async fn tasks(
    State(state): State<AppState>,
    auth: Auth,
) -> Result<Json<serde_json::Value>, ApiError> {
    let tasks = crate::ai::tasks::list(state.db(), &auth.user.id).await?;
    Ok(Json(serde_json::json!({ "tasks": tasks })))
}

/// `GET /ai/tasks/{id}`.
pub async fn task(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<Json<crate::ai::tasks::AiTask>, ApiError> {
    crate::ai::tasks::get(state.db(), &auth.user.id, &id)
        .await?
        .map(Json)
        .ok_or_else(ApiError::not_found)
}

/// `DELETE /ai/tasks/{id}`: stops a task (`204`).
pub async fn cancel_task(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    if crate::ai::tasks::cancel(state.db(), &auth.user.id, &id).await? {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShowRequest {
    /// The version to show; `null` for the original.
    version_id: Option<String>,
}

/// `PUT /assets/{id}/version`: which version the photo shows (`null`: the original).
pub async fn show_version(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    ApiJson(request): ApiJson<ShowRequest>,
) -> Result<Json<crate::library::assets::Asset>, ApiError> {
    let id = id.to_lowercase();
    if !crate::library::versions::show(
        state.db(),
        &auth.user.id,
        &id,
        request.version_id.as_deref(),
    )
    .await?
    {
        return Err(ApiError::not_found());
    }
    crate::library::assets::get(state.db().read(), &auth.user.id, &id)
        .await?
        .map(Json)
        .ok_or_else(ApiError::not_found)
}

/// `DELETE /assets/{id}/versions/{version}`: removes a version and its file (`204`).
pub async fn remove_version(
    State(state): State<AppState>,
    auth: Auth,
    Path((id, version)): Path<(String, String)>,
) -> Result<StatusCode, ApiError> {
    if crate::library::versions::remove(
        state.db(),
        state.derived_dir(),
        &auth.user.id,
        &id.to_lowercase(),
        &version,
    )
    .await?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(ApiError::not_found())
    }
}

/// Versions made on a device may be this big.
const MAX_VERSION_BYTES: usize = 64 * 1024 * 1024;

/// `POST /assets/{id}/versions`: a version made on a device (e.g. cut out with Apple's own
/// tools on the iPhone). Body: the PNG or JPEG; headers `Content-Type`, `Halden-Sha256`,
/// `Halden-Kind` (`background`, `erase` or `prompt`) and `Halden-Model` (what made it). It is
/// credited as made with AI like the server's own, and shown at once. `201` with the asset.
pub async fn upload_version(
    State(state): State<AppState>,
    auth: Auth,
    Path(id): Path<String>,
    headers: axum::http::HeaderMap,
    body: axum::body::Body,
) -> Result<(StatusCode, Json<crate::library::assets::Asset>), ApiError> {
    use crate::library::versions::{NewVersion, VersionKind};
    let text = |name: &str| {
        headers
            .get(name)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let mime: &'static str = match text("content-type").as_str() {
        "image/png" => "image/png",
        "image/jpeg" => "image/jpeg",
        _ => {
            return Err(ApiError::unsupported_media_type(
                "Versions must be PNG or JPEG.",
            ));
        }
    };
    let kind = match text("halden-kind").as_str() {
        "background" => VersionKind::Background,
        "erase" => VersionKind::Erase,
        "prompt" => VersionKind::Prompt,
        _ => {
            return Err(ApiError::validation(
                "Halden-Kind must be background, erase or prompt.",
            ));
        }
    };
    let model = text("halden-model");
    if model.is_empty() || model.len() > 80 {
        return Err(ApiError::validation(
            "Halden-Model must name what made it (at most 80 characters).",
        ));
    }
    let expected = text("halden-sha256").to_ascii_lowercase();
    let data = axum::body::to_bytes(body, MAX_VERSION_BYTES)
        .await
        .map_err(|_| ApiError::too_large("Versions may have at most 64 MiB."))?;
    let actual = {
        use sha2::Digest;
        hex::encode(sha2::Sha256::digest(&data))
    };
    if actual != expected {
        return Err(ApiError::validation(
            "The file does not match Halden-Sha256.",
        ));
    }
    let size = tokio::task::spawn_blocking({
        let data = data.clone();
        move || {
            image::ImageReader::new(std::io::Cursor::new(data))
                .with_guessed_format()
                .ok()?
                .into_dimensions()
                .ok()
        }
    })
    .await
    .ok()
    .flatten()
    .ok_or_else(|| ApiError::validation("The file is not a picture."))?;
    let id = id.to_lowercase();
    let version = crate::library::versions::add(
        state.db(),
        state.derived_dir(),
        &auth.user.id,
        &id,
        NewVersion {
            kind,
            prompt: None,
            model: &model,
            mime,
            data: data.to_vec(),
            width: size.0,
            height: size.1,
        },
    )
    .await
    .map_err(|error| {
        tracing::error!(%error, "could not store a version");
        ApiError::internal()
    })?;
    if version.is_none() {
        return Err(ApiError::not_found());
    }
    let asset = crate::library::assets::get(state.db().read(), &auth.user.id, &id)
        .await?
        .ok_or_else(ApiError::not_found)?;
    Ok((StatusCode::CREATED, Json(asset)))
}
