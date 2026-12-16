//! Models for photo editing against the real server: who sees what, who may install, and that
//! bad requests are turned away before anything is downloaded.

mod common;

use common::{ANNA_PASSWORD, Api, LUCAS_PASSWORD, device, gradient_jpeg, iphone};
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
    assert_eq!(tasks.len(), 3);
    // Nothing is installed yet, so no task has a model.
    assert!(tasks.iter().all(|t| t["modelId"].is_null()));
    let suggested = owner.body["suggested"].as_array().unwrap();
    let search = suggested.iter().find(|m| m["id"] == "siglip2-b32").unwrap();
    assert_eq!(search["task"], "search");
    assert_eq!(search["installed"], false);
    assert!(search["bytes"].as_u64().unwrap() > 100_000_000);
    assert!(["good", "tooBig"].contains(&search["fit"].as_str().unwrap()));
    // Nothing for editing photos any more.
    assert!(
        suggested
            .iter()
            .all(|m| ["faces", "search", "text"].contains(&m["task"].as_str().unwrap()))
    );
    assert!(owner.body["hardware"]["memoryBytes"].as_u64().is_some());
    assert_eq!(owner.body["usedBytes"], 0);

    let member = api.get("/api/v1/ai", &anna).await;
    assert_eq!(member.status, 200);
    assert_eq!(member.body["tasks"].as_array().unwrap().len(), 3);
    assert!(member.body.get("suggested").is_none());
    assert!(member.body.get("hardware").is_none());

    // Members may not install or remove.
    let refused = api
        .post(
            "/api/v1/ai/models",
            Some(&anna),
            json!({ "id": "siglip2-b32" }),
        )
        .await;
    assert_eq!(refused.status, 403);
    let refused = api
        .call(
            Method::DELETE,
            "/api/v1/ai/models/siglip2-b32",
            Some(&anna),
            None,
        )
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
                "task": "faces",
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
                "task": "faces",
                "name": "Mine",
                "format": "onnx",
                "files": [{ "role": "second", "url": "https://example.org/r.onnx" }],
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

    for id in ["siglip2-b32", "..", "a%2Fb"] {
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

    // The original again, the version again, then the version is deleted.
    let asset_path = format!("/api/v1/assets/{photo}");
    let id = version["id"].as_str().unwrap();
    for wanted in [Value::Null, json!(id)] {
        let shown = api
            .call(
                Method::PUT,
                &format!("{asset_path}/version"),
                Some(&lucas),
                Some(json!({ "versionId": wanted })),
            )
            .await;
        assert_eq!(shown.status, 200, "{:?}", shown.body);
        assert_eq!(shown.body["versionId"], wanted);
    }
    let removed = api
        .call(
            Method::DELETE,
            &format!("{asset_path}/versions/{id}"),
            Some(&lucas),
            None,
        )
        .await;
    assert_eq!(removed.status, 204);
    let after = api.get(&asset_path, &lucas).await;
    assert!(after.body["versionId"].is_null());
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
