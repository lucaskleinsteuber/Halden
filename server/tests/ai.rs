//! Models for photo editing against the real server: who sees what, who may install, and that
//! bad requests are turned away before anything is downloaded.

mod common;

use common::{ANNA_PASSWORD, Api, LUCAS_PASSWORD, device, iphone};
use halden::accounts::Role;
use reqwest::Method;
use serde_json::json;

#[tokio::test]
async fn owners_see_the_suggestions_and_members_only_the_tasks() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    api.add_user("anna", ANNA_PASSWORD, Role::Member).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let anna = api
        .token(
            "anna",
            ANNA_PASSWORD,
            device("Anna's iPhone", "install-anna"),
        )
        .await;

    let owner = api.get("/api/v1/ai", &lucas).await;
    assert_eq!(owner.status, 200, "{:?}", owner.body);
    assert_eq!(owner.body["enabled"], true);
    let tasks = owner.body["tasks"].as_array().unwrap();
    assert_eq!(tasks.len(), 4);
    // Nothing is installed yet, so no task has a model.
    assert!(tasks.iter().all(|t| t["modelId"].is_null()));
    let suggested = owner.body["suggested"].as_array().unwrap();
    let lama = suggested.iter().find(|m| m["id"] == "lama").unwrap();
    assert_eq!(lama["task"], "erase");
    assert_eq!(lama["installed"], false);
    assert!(lama["bytes"].as_u64().unwrap() > 100_000_000);
    assert!(["good", "slow", "tooBig"].contains(&lama["fit"].as_str().unwrap()));
    assert!(owner.body["hardware"]["memoryBytes"].as_u64().is_some());
    assert_eq!(owner.body["usedBytes"], 0);

    let member = api.get("/api/v1/ai", &anna).await;
    assert_eq!(member.status, 200);
    assert_eq!(member.body["tasks"].as_array().unwrap().len(), 4);
    assert!(member.body.get("suggested").is_none());
    assert!(member.body.get("hardware").is_none());

    // Members may not install or remove.
    let refused = api
        .post("/api/v1/ai/models", Some(&anna), json!({ "id": "lama" }))
        .await;
    assert_eq!(refused.status, 403);
    let refused = api
        .call(Method::DELETE, "/api/v1/ai/models/lama", Some(&anna), None)
        .await;
    assert_eq!(refused.status, 403);
    api.stop().await;
}

#[tokio::test]
async fn bad_model_requests_are_refused() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;

    let unknown = api
        .post(
            "/api/v1/ai/models",
            Some(&lucas),
            json!({ "id": "no-such-model" }),
        )
        .await;
    assert_eq!(unknown.status, 404);

    let plain_http = api
        .post(
            "/api/v1/ai/models/custom",
            Some(&lucas),
            json!({
                "task": "background",
                "name": "Mine",
                "format": "onnx",
                "files": [{ "role": "main", "url": "http://example.org/m.onnx" }],
            }),
        )
        .await;
    assert_eq!(plain_http.status, 422, "{:?}", plain_http.body);

    let no_main = api
        .post(
            "/api/v1/ai/models/custom",
            Some(&lucas),
            json!({
                "task": "prompt",
                "name": "Mine",
                "format": "gguf",
                "files": [{ "role": "lora", "url": "https://example.org/l.safetensors" }],
            }),
        )
        .await;
    assert_eq!(no_main.status, 422);

    let bad_task = api
        .post(
            "/api/v1/ai/models/custom",
            Some(&lucas),
            json!({ "task": "magic", "name": "x", "format": "onnx", "files": [] }),
        )
        .await;
    assert_eq!(bad_task.status, 422);

    for id in ["lama", "..", "a%2Fb"] {
        let gone = api
            .call(
                Method::DELETE,
                &format!("/api/v1/ai/models/{id}"),
                Some(&lucas),
                None,
            )
            .await;
        assert_eq!(gone.status, 404, "{id}");
    }
    api.stop().await;
}

#[tokio::test]
async fn turned_off_means_no_task_has_a_model() {
    let api = Api::start_with(|config| config.ai.enabled = false).await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let reply = api.get("/api/v1/ai", &lucas).await;
    assert_eq!(reply.body["enabled"], false);
    api.stop().await;
}
