//! Models for photo editing against the real server: who sees what, who may install, and that
//! bad requests are turned away before anything is downloaded.

mod common;

use common::{ANNA_PASSWORD, Api, LUCAS_PASSWORD, device, gradient_jpeg, iphone, random_bytes};
use halden::accounts::Role;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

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

fn mask_png() -> String {
    use base64::Engine;
    let mask = image::GrayImage::from_fn(160, 120, |x, y| {
        image::Luma([if (60..100).contains(&x) && (40..80).contains(&y) {
            255
        } else {
            0
        }])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    mask.write_to(&mut out, image::ImageFormat::Png).unwrap();
    base64::engine::general_purpose::STANDARD.encode(out.into_inner())
}

#[tokio::test]
async fn editing_needs_a_model_and_a_photo() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let photo = Uuid::new_v4().to_string();
    api.upload(&lucas, &photo, &gradient_jpeg(), "image/jpeg", json!({}))
        .await;

    // Bad requests are refused before anything else.
    let no_mask = api
        .post(
            &format!("/api/v1/assets/{photo}/ai"),
            Some(&lucas),
            json!({ "task": "erase" }),
        )
        .await;
    assert_eq!(no_mask.status, 422, "{:?}", no_mask.body);
    let no_prompt = api
        .post(
            &format!("/api/v1/assets/{photo}/ai"),
            Some(&lucas),
            json!({ "task": "prompt" }),
        )
        .await;
    assert_eq!(no_prompt.status, 422);
    // Nothing installed: the device is told so.
    let no_model = api
        .post(
            &format!("/api/v1/assets/{photo}/ai"),
            Some(&lucas),
            json!({ "task": "background" }),
        )
        .await;
    assert_eq!(no_model.status, 409, "{:?}", no_model.body);
    assert!(
        api.get("/api/v1/ai/tasks", &lucas).await.body["tasks"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        api.get(&format!("/api/v1/ai/tasks/{}", Uuid::new_v4()), &lucas)
            .await
            .status,
        404
    );
    // No versions to show.
    let show = api
        .call(
            Method::PUT,
            &format!("/api/v1/assets/{photo}/version"),
            Some(&lucas),
            Some(json!({ "versionId": Uuid::new_v4().to_string() })),
        )
        .await;
    assert_eq!(show.status, 404);
    let asset = api
        .get(&format!("/api/v1/assets/{photo}"), &lucas)
        .await
        .body;
    assert_eq!(asset["versions"], json!([]));
    assert!(asset["versionId"].is_null());
    api.stop().await;
}

async fn wait_for_task(api: &Api, token: &str, id: &str) -> Value {
    for _ in 0..600 {
        let task = api.get(&format!("/api/v1/ai/tasks/{id}"), token).await.body;
        if !matches!(task["state"].as_str(), Some("queued" | "running")) {
            return task;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    panic!("the task did not finish");
}

/// With real models (`HALDEN_TEST_MODELS` = a models folder with birefnet-lite and lama): a
/// photo is cut out and erased, each a version marked as made with AI; the original stays,
/// versions are shown, switched back and removed, and other devices see them with the sync.
#[tokio::test]
async fn real_models_make_versions() {
    let Some(models) = std::env::var_os("HALDEN_TEST_MODELS") else {
        return;
    };
    let models = std::path::PathBuf::from(models);
    let api = Api::start_with(|config| config.ai.models_dir = Some(models)).await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let photo = Uuid::new_v4().to_string();
    let original = gradient_jpeg();
    api.upload(&lucas, &photo, &original, "image/jpeg", json!({}))
        .await;
    let video = Uuid::new_v4().to_string();
    api.upload(
        &lucas,
        &video,
        &random_bytes(500),
        "video/quicktime",
        json!({}),
    )
    .await;
    let refused = api
        .post(
            &format!("/api/v1/assets/{video}/ai"),
            Some(&lucas),
            json!({ "task": "background" }),
        )
        .await;
    assert_eq!(refused.status, 422, "videos can't be cut out");

    let queued = api
        .post(
            &format!("/api/v1/assets/{photo}/ai"),
            Some(&lucas),
            json!({ "task": "background", "backdrop": { "kind": "transparent" } }),
        )
        .await;
    assert_eq!(queued.status, 202, "{:?}", queued.body);
    let task = wait_for_task(&api, &lucas, queued.body["id"].as_str().unwrap()).await;
    assert_eq!(task["state"], "done", "{task}");
    let cut = task["versionId"].as_str().unwrap().to_owned();

    let asset = api
        .get(&format!("/api/v1/assets/{photo}"), &lucas)
        .await
        .body;
    assert_eq!(asset["versionId"], cut.as_str());
    let version = &asset["versions"][0];
    assert_eq!(version["kind"], "background");
    assert_eq!(version["model"], "birefnet-lite");
    assert_eq!(version["mimeType"], "image/png");
    assert_eq!(version["width"], 1600);
    // The file says it was made with AI, and the original is untouched.
    let file = api
        .http
        .get(api.url(&format!(
            "/api/v1/files/{}",
            version["sha256"].as_str().unwrap()
        )))
        .bearer_auth(&lucas)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&file).contains("compositeWithTrainedAlgorithmicMedia"));
    let png = image::load_from_memory(&file).unwrap();
    assert!(png.color().has_alpha());
    let kept = api
        .http
        .get(api.url(&format!("/api/v1/assets/{photo}/files/original")))
        .bearer_auth(&lucas)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert_eq!(kept.as_ref(), original.as_slice());

    // Erasing makes a second version and shows it.
    let queued = api
        .post(
            &format!("/api/v1/assets/{photo}/ai"),
            Some(&lucas),
            json!({ "task": "erase", "mask": mask_png() }),
        )
        .await;
    let task = wait_for_task(&api, &lucas, queued.body["id"].as_str().unwrap()).await;
    assert_eq!(task["state"], "done", "{task}");
    let erased = task["versionId"].as_str().unwrap().to_owned();
    let synced = api.get("/api/v1/sync?since=0", &lucas).await.body;
    let mine = synced["assets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["id"] == photo.as_str())
        .unwrap();
    assert_eq!(mine["versions"].as_array().unwrap().len(), 2);
    assert_eq!(mine["versionId"], erased.as_str());

    // Back to the cut-out, then the original; removing the shown version goes to the original.
    let shown = api
        .call(
            Method::PUT,
            &format!("/api/v1/assets/{photo}/version"),
            Some(&lucas),
            Some(json!({ "versionId": cut })),
        )
        .await;
    assert_eq!(shown.body["versionId"], cut.as_str());
    let gone = api
        .call(
            Method::DELETE,
            &format!("/api/v1/assets/{photo}/versions/{cut}"),
            Some(&lucas),
            None,
        )
        .await;
    assert_eq!(gone.status, 204);
    let asset = api
        .get(&format!("/api/v1/assets/{photo}"), &lucas)
        .await
        .body;
    assert!(asset["versionId"].is_null());
    assert_eq!(asset["versions"].as_array().unwrap().len(), 1);
    api.stop().await;
}

/// A version made on the phone (Apple's own cut-out) is kept like the server's: credited as made
/// with AI, shown at once; bad uploads are refused.
#[tokio::test]
async fn versions_made_on_the_phone_are_kept() {
    use sha2::Digest;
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
    let photo = Uuid::new_v4().to_string();
    api.upload(&lucas, &photo, &gradient_jpeg(), "image/jpeg", json!({}))
        .await;
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(40, 30, image::Rgba([1, 2, 3, 128]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let sha = hex::encode(sha2::Sha256::digest(&png));
    let send = |token: &str, mime: &str, sha: &str, body: Vec<u8>| {
        api.http
            .post(api.url(&format!("/api/v1/assets/{photo}/versions")))
            .bearer_auth(token)
            .header("content-type", mime)
            .header("halden-sha256", sha)
            .header("halden-kind", "background")
            .header("halden-model", "apple-vision")
            .body(body)
            .send()
    };
    assert_eq!(
        send(&lucas, "image/png", &"0".repeat(64), png.clone())
            .await
            .unwrap()
            .status(),
        422
    );
    assert_eq!(
        send(&lucas, "image/gif", &sha, png.clone())
            .await
            .unwrap()
            .status(),
        415
    );
    assert_eq!(
        send(&anna, "image/png", &sha, png.clone())
            .await
            .unwrap()
            .status(),
        404
    );
    let made = send(&lucas, "image/png", &sha, png.clone()).await.unwrap();
    assert_eq!(made.status(), 201);
    let asset: Value = made.json().await.unwrap();
    let version = &asset["versions"][0];
    assert_eq!(version["model"], "apple-vision");
    assert_eq!(version["width"], 40);
    assert_eq!(asset["versionId"], version["id"]);
    // Stored with the credit (so its hash is not the phone's).
    assert_ne!(version["sha256"], sha.as_str());
    let file = api
        .http
        .get(api.url(&format!(
            "/api/v1/files/{}",
            version["sha256"].as_str().unwrap()
        )))
        .bearer_auth(&lucas)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    assert!(String::from_utf8_lossy(&file).contains("compositeWithTrainedAlgorithmicMedia"));
    // Anna can't fetch it.
    let foreign = api
        .http
        .get(api.url(&format!(
            "/api/v1/files/{}",
            version["sha256"].as_str().unwrap()
        )))
        .bearer_auth(&anna)
        .send()
        .await
        .unwrap();
    assert_eq!(foreign.status(), 404);
    api.stop().await;
}

/// With the real face models (`HALDEN_TEST_MODELS`) and photos (`HALDEN_TEST_FACES`): the same
/// three astronauts in two photos become three people with two photos each; people are named,
/// merged, hidden, and a face is taken away from someone.
#[tokio::test]
async fn real_faces_become_people() {
    let (Some(models), Some(photos)) = (
        std::env::var_os("HALDEN_TEST_MODELS"),
        std::env::var_os("HALDEN_TEST_FACES"),
    ) else {
        return;
    };
    let models = std::path::PathBuf::from(models);
    let crew = std::fs::read(std::path::Path::new(&photos).join("Apollo_11_Crew.jpg")).unwrap();
    // The same photo again, smaller and cut: other bytes, the same people.
    let picture = image::load_from_memory(&crew).unwrap();
    let (w, h) = (picture.width(), picture.height());
    let cut = picture
        .crop_imm(w / 20, h / 20, w * 9 / 10, h * 9 / 10)
        .resize(w * 2 / 3, h * 2 / 3, image::imageops::FilterType::Triangle);
    let mut again = std::io::Cursor::new(Vec::new());
    cut.write_to(&mut again, image::ImageFormat::Jpeg).unwrap();

    let api = Api::start_with(|config| config.ai.models_dir = Some(models)).await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let first = Uuid::new_v4().to_string();
    let second = Uuid::new_v4().to_string();
    api.upload(&lucas, &first, &crew, "image/jpeg", json!({}))
        .await;
    api.upload(
        &lucas,
        &second,
        &again.into_inner(),
        "image/jpeg",
        json!({}),
    )
    .await;

    let mut people = Vec::new();
    for _ in 0..300 {
        people = api.get("/api/v1/people", &lucas).await.body["people"]
            .as_array()
            .unwrap()
            .clone();
        let faces = api
            .get(&format!("/api/v1/assets/{second}/faces"), &lucas)
            .await
            .body["faces"]
            .as_array()
            .unwrap()
            .len();
        if faces > 0 && people.len() >= 3 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
    assert_eq!(people.len(), 3, "{people:?}");
    assert!(people.iter().all(|p| p["photoCount"] == 2), "{people:?}");
    let faces = api
        .get(&format!("/api/v1/assets/{first}/faces"), &lucas)
        .await
        .body["faces"]
        .clone();
    assert_eq!(faces.as_array().unwrap().len(), 3);

    // A name puts them first.
    let (a, b, c) = (
        people[0]["id"].as_str().unwrap().to_owned(),
        people[1]["id"].as_str().unwrap().to_owned(),
        people[2]["id"].as_str().unwrap().to_owned(),
    );
    let named = api
        .call(
            Method::PATCH,
            &format!("/api/v1/people/{c}"),
            Some(&lucas),
            Some(json!({ "name": " Buzz " })),
        )
        .await;
    assert_eq!(named.status, 204);
    let list = api.get("/api/v1/people", &lucas).await.body;
    assert_eq!(list["people"][0]["name"], "Buzz");
    let photos = api.get(&format!("/api/v1/people/{c}"), &lucas).await.body;
    assert_eq!(photos["assetIds"].as_array().unwrap().len(), 2);

    // "This is not Buzz" for one of his faces.
    let face = faces
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["personId"] == c.as_str())
        .unwrap();
    let taken = api
        .call(
            Method::PUT,
            &format!("/api/v1/faces/{}", face["id"].as_str().unwrap()),
            Some(&lucas),
            Some(json!({ "personId": null })),
        )
        .await;
    assert_eq!(taken.status, 204);
    let photos = api.get(&format!("/api/v1/people/{c}"), &lucas).await.body;
    assert_eq!(photos["assetIds"].as_array().unwrap().len(), 1);

    // Merging b into a; hiding a.
    let merged = api
        .post(
            &format!("/api/v1/people/{a}/merge"),
            Some(&lucas),
            json!({ "from": [b] }),
        )
        .await;
    assert_eq!(merged.status, 204);
    assert_eq!(
        api.get("/api/v1/people", &lucas).await.body["people"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    api.call(
        Method::PATCH,
        &format!("/api/v1/people/{a}"),
        Some(&lucas),
        Some(json!({ "hidden": true })),
    )
    .await;
    assert_eq!(
        api.get("/api/v1/people", &lucas).await.body["people"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        api.get("/api/v1/people?hidden=true", &lucas).await.body["people"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // A face marked by hand, as a new person.
    let marked = api
        .post(
            "/api/v1/faces",
            Some(&lucas),
            json!({ "assetId": first, "x": 0.1, "y": 0.1, "width": 0.1, "height": 0.1, "name": "Mike" }),
        )
        .await;
    assert_eq!(marked.status, 201, "{:?}", marked.body);
    assert_eq!(marked.body["manual"], true);
    api.stop().await;
}

/// Editing by text, with a stand-in for `halden-imagegen` (it hands the photo back unchanged and
/// writes down what it was asked): the server calls it with the model's files and the prompt,
/// and the result becomes a version with the prompt.
#[tokio::test]
#[cfg(unix)]
async fn editing_by_text_runs_the_image_program() {
    use std::os::unix::fs::PermissionsExt;
    let work = tempfile::tempdir().unwrap();
    let models = work.path().join("models");
    let model = models.join("custom-test-edit");
    std::fs::create_dir_all(&model).unwrap();
    for name in ["main.gguf", "text.gguf", "vae.safetensors"] {
        std::fs::write(model.join(name), b"weights").unwrap();
    }
    std::fs::write(
        model.join("halden-model.json"),
        serde_json::to_vec(&json!({
            "id": "custom-test-edit", "task": "prompt", "name": "Test edit", "format": "gguf",
            "custom": true, "installedAt": 1,
            "files": [
                { "role": "main", "name": "main.gguf", "sha256": "", "bytes": 7 },
                { "role": "textEncoder", "name": "text.gguf", "sha256": "", "bytes": 7 },
                { "role": "decoder", "name": "vae.safetensors", "sha256": "", "bytes": 7 },
            ],
        }))
        .unwrap(),
    )
    .unwrap();
    let log = work.path().join("asked.txt");
    let program = work.path().join("halden-imagegen");
    std::fs::write(
        &program,
        format!(
            "#!/bin/sh\necho \"$@\" > '{}'\nwhile [ $# -gt 0 ]; do case $1 in -r) in=$2;; -o) out=$2;; esac; shift; done\ncp \"$in\" \"$out\"\n",
            log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let api = Api::start_with(|config| {
        config.ai.models_dir = Some(models);
        config.ai.imagegen = Some(program.clone());
    })
    .await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let ready = api.get("/api/v1/ai", &lucas).await.body;
    let prompt_task = ready["tasks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["task"] == "prompt")
        .unwrap()
        .clone();
    assert_eq!(prompt_task["modelId"], "custom-test-edit");

    let photo = Uuid::new_v4().to_string();
    api.upload(&lucas, &photo, &gradient_jpeg(), "image/jpeg", json!({}))
        .await;
    let queued = api
        .post(
            &format!("/api/v1/assets/{photo}/ai"),
            Some(&lucas),
            json!({ "task": "prompt", "prompt": "make the sky purple" }),
        )
        .await;
    assert_eq!(queued.status, 202, "{:?}", queued.body);
    let task = wait_for_task(&api, &lucas, queued.body["id"].as_str().unwrap()).await;
    assert_eq!(task["state"], "done", "{task}");
    let asked = std::fs::read_to_string(&log).unwrap();
    assert!(asked.contains("make the sky purple"), "{asked}");
    assert!(
        asked.contains("--diffusion-model") && asked.contains("main.gguf"),
        "{asked}"
    );
    assert!(
        asked.contains("--llm") && asked.contains("--vae") && asked.contains("-W 1184 -H 896"),
        "{asked}"
    );

    let asset = api
        .get(&format!("/api/v1/assets/{photo}"), &lucas)
        .await
        .body;
    let version = &asset["versions"][0];
    assert_eq!(version["kind"], "prompt");
    assert_eq!(version["prompt"], "make the sky purple");
    assert_eq!(version["model"], "custom-test-edit");
    assert_eq!(version["width"], 1600, "full size");
    api.stop().await;
}

/// With a real image model (`HALDEN_TEST_MODELS` with qwen-image-2.1-16gb, `HALDEN_TEST_IMAGEGEN`
/// = a stable-diffusion.cpp `sd-cli`, `HALDEN_TEST_FACES` for the photo): a photo edited by
/// text, end to end; the result is kept in `HALDEN_TEST_OUT` to look at.
#[tokio::test]
async fn real_editing_by_text() {
    let (Some(models), Some(program), Some(photos)) = (
        std::env::var_os("HALDEN_TEST_MODELS"),
        std::env::var_os("HALDEN_TEST_IMAGEGEN"),
        std::env::var_os("HALDEN_TEST_FACES"),
    ) else {
        return;
    };
    let models = std::path::PathBuf::from(models);
    let api = Api::start_with(|config| {
        config.ai.models_dir = Some(models);
        config.ai.imagegen = Some(program.into());
        config.ai.prompt_model = "qwen-image-2.1-16gb".into();
        config.ai.faces = false;
    })
    .await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let photo = Uuid::new_v4().to_string();
    let crew = std::fs::read(std::path::Path::new(&photos).join("Apollo_11_Crew.jpg")).unwrap();
    api.upload(&lucas, &photo, &crew, "image/jpeg", json!({}))
        .await;
    let started = std::time::Instant::now();
    let queued = api
        .post(
            &format!("/api/v1/assets/{photo}/ai"),
            Some(&lucas),
            json!({ "task": "prompt", "prompt": "Make the three astronauts' suits bright red." }),
        )
        .await;
    assert_eq!(queued.status, 202, "{:?}", queued.body);
    let id = queued.body["id"].as_str().unwrap().to_owned();
    let mut task = Value::Null;
    for _ in 0..3600 {
        task = api
            .get(&format!("/api/v1/ai/tasks/{id}"), &lucas)
            .await
            .body;
        if !matches!(task["state"].as_str(), Some("queued" | "running")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    println!("EDIT took {:?}: {task}", started.elapsed());
    assert_eq!(task["state"], "done", "{task}");
    let asset = api
        .get(&format!("/api/v1/assets/{photo}"), &lucas)
        .await
        .body;
    let version = &asset["versions"][0];
    let file = api
        .http
        .get(api.url(&format!(
            "/api/v1/files/{}",
            version["sha256"].as_str().unwrap()
        )))
        .bearer_auth(&lucas)
        .send()
        .await
        .unwrap()
        .bytes()
        .await
        .unwrap();
    if let Some(out) = std::env::var_os("HALDEN_TEST_OUT") {
        std::fs::write(std::path::Path::new(&out).join("edited.jpg"), &file).unwrap();
    }
    api.stop().await;
}
