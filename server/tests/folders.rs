//! Hidden photos and folders for albums against the real server.

mod common;

use common::{ANNA_PASSWORD, Api, LUCAS_PASSWORD, device, iphone, random_bytes};
use halden::accounts::Role;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

async fn photo(api: &Api, token: &str) -> String {
    let id = Uuid::new_v4().to_string();
    api.upload(
        token,
        &id,
        &random_bytes(300),
        "image/heic",
        json!({ "takenAt": 1_795_443_730_000_i64 }),
    )
    .await;
    id
}

async fn patch(api: &Api, path: &str, token: &str, body: Value) -> common::Reply {
    api.call(Method::PATCH, path, Some(token), Some(body)).await
}

#[tokio::test]
async fn hidden_photos_sync_and_stay_out_of_lists() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let (a, b, c) = (
        photo(&api, &lucas).await,
        photo(&api, &lucas).await,
        photo(&api, &lucas).await,
    );
    let since = api.get("/api/v1/sync?since=0", &lucas).await.body["nextSince"]
        .as_i64()
        .unwrap();

    let hidden = patch(
        &api,
        &format!("/api/v1/assets/{a}"),
        &lucas,
        json!({ "hidden": true }),
    )
    .await;
    assert_eq!(hidden.status, 200, "{:?}", hidden.body);
    assert!(hidden.body["hiddenAt"].as_i64().is_some());

    let bulk = api
        .post(
            "/api/v1/assets/hidden",
            Some(&lucas),
            json!({ "ids": [b, "not-a-photo"], "hidden": true }),
        )
        .await;
    assert_eq!(bulk.body["changed"], 1);

    // Other devices learn about it with the sync.
    let page = api
        .get(&format!("/api/v1/sync?since={since}"), &lucas)
        .await
        .body;
    let changed: Vec<&Value> = page["assets"].as_array().unwrap().iter().collect();
    assert_eq!(changed.len(), 2);
    assert!(changed.iter().all(|asset| asset["hiddenAt"].is_i64()));

    // Hidden photos don't ask for a place.
    let without = api
        .get("/api/v1/assets/without-location", &lucas)
        .await
        .body;
    let ids: Vec<&str> = without["assets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|asset| asset["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, vec![c.as_str()]);

    // Shown again.
    let shown = patch(
        &api,
        &format!("/api/v1/assets/{a}"),
        &lucas,
        json!({ "hidden": false }),
    )
    .await;
    assert!(shown.body["hiddenAt"].is_null());
    // Hiding again what is hidden changes nothing.
    let again = api
        .post(
            "/api/v1/assets/hidden",
            Some(&lucas),
            json!({ "ids": [b], "hidden": true }),
        )
        .await;
    assert_eq!(again.body["changed"], 1);
    api.stop().await;
}

#[tokio::test]
async fn folders_hold_albums_and_folders() {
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

    let trips = api
        .post(
            "/api/v1/album-folders",
            Some(&lucas),
            json!({ "name": "  Trips " }),
        )
        .await;
    assert_eq!(trips.status, 201, "{:?}", trips.body);
    assert_eq!(trips.body["name"], "Trips");
    assert!(trips.body["parentId"].is_null());
    let trips_id = trips.body["id"].as_str().unwrap().to_owned();

    let year_id = Uuid::new_v4().to_string();
    let year = api
        .post(
            "/api/v1/album-folders",
            Some(&lucas),
            json!({ "id": year_id, "name": "2026", "parentId": trips_id }),
        )
        .await;
    assert_eq!(year.status, 201);
    assert_eq!(year.body["parentId"], trips_id.as_str());
    // The same id again: the folder that is there.
    let again = api
        .post(
            "/api/v1/album-folders",
            Some(&lucas),
            json!({ "id": year_id, "name": "2026", "parentId": trips_id }),
        )
        .await;
    assert_eq!(again.status, 200);

    // An album goes into the inner folder.
    let album = api
        .post("/api/v1/albums", Some(&lucas), json!({ "name": "Italy" }))
        .await
        .body;
    let album_id = album["id"].as_str().unwrap().to_owned();
    assert!(album["folderId"].is_null());
    let moved = patch(
        &api,
        &format!("/api/v1/albums/{album_id}"),
        &lucas,
        json!({ "folderId": year_id }),
    )
    .await;
    assert_eq!(moved.body["folderId"], year_id.as_str());
    // Not into a folder that doesn't exist, nor one of another account.
    let annas_folder = api
        .post(
            "/api/v1/album-folders",
            Some(&anna),
            json!({ "name": "Anna's" }),
        )
        .await
        .body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for folder in [Uuid::new_v4().to_string(), annas_folder.clone()] {
        let refused = patch(
            &api,
            &format!("/api/v1/albums/{album_id}"),
            &lucas,
            json!({ "folderId": folder }),
        )
        .await;
        assert_eq!(refused.status, 422);
    }

    // A folder can't go into itself or a folder inside it.
    for parent in [&trips_id, &year_id] {
        let refused = patch(
            &api,
            &format!("/api/v1/album-folders/{trips_id}"),
            &lucas,
            json!({ "parentId": parent }),
        )
        .await;
        assert_eq!(refused.status, 422, "{parent}");
    }
    // Renaming and moving to the top work.
    let renamed = patch(
        &api,
        &format!("/api/v1/album-folders/{year_id}"),
        &lucas,
        json!({ "name": "Twenty-six" }),
    )
    .await;
    assert_eq!(renamed.body["name"], "Twenty-six");
    assert_eq!(renamed.body["parentId"], trips_id.as_str());

    // Anna sees none of Lucas' folders.
    let annas = api.get("/api/v1/album-folders", &anna).await.body;
    assert_eq!(annas["folders"].as_array().unwrap().len(), 1);
    let foreign = api
        .get(&format!("/api/v1/album-folders/{trips_id}"), &anna)
        .await;
    assert_eq!(foreign.status, 404);

    // Deleting the inner folder moves the album up into Trips.
    let deleted = api
        .call(
            Method::DELETE,
            &format!("/api/v1/album-folders/{year_id}"),
            Some(&lucas),
            None,
        )
        .await;
    assert_eq!(deleted.status, 204);
    let album = api
        .get(&format!("/api/v1/albums/{album_id}"), &lucas)
        .await
        .body;
    assert_eq!(album["folderId"], trips_id.as_str());
    let list = api.get("/api/v1/album-folders", &lucas).await.body;
    assert_eq!(list["folders"].as_array().unwrap().len(), 1);

    // Devices get folders with the sync, the deleted one as a tombstone.
    let page = api.get("/api/v1/sync?since=0", &lucas).await.body;
    let folders = page["albumFolders"].as_array().unwrap();
    assert_eq!(folders.len(), 2);
    let gone = folders
        .iter()
        .find(|f| f["id"] == year_id.as_str())
        .unwrap();
    assert!(gone["deletedAt"].is_i64());
    api.stop().await;
}

#[tokio::test]
async fn folders_have_a_depth_limit() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let mut parent: Option<String> = None;
    for level in 0..halden::library::folders::MAX_DEPTH {
        let reply = api
            .post(
                "/api/v1/album-folders",
                Some(&lucas),
                json!({ "name": format!("Level {level}"), "parentId": parent }),
            )
            .await;
        assert_eq!(reply.status, 201, "{level}: {:?}", reply.body);
        parent = Some(reply.body["id"].as_str().unwrap().to_owned());
    }
    let too_deep = api
        .post(
            "/api/v1/album-folders",
            Some(&lucas),
            json!({ "name": "One more", "parentId": parent }),
        )
        .await;
    assert_eq!(too_deep.status, 422);
    api.stop().await;
}

/// Photos say how they were taken (selfie, panorama, screenshot), for the media type views;
/// a video's modes don't fit a photo and the other way round.
#[tokio::test]
async fn photos_and_videos_keep_their_own_capture_modes() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let cases = [
        ("image/heic", "selfie", Some("selfie")),
        ("image/heic", "panorama", Some("panorama")),
        ("image/heic", "screenshot", Some("screenshot")),
        ("image/heic", "timelapse", None),
        (
            "video/quicktime",
            "screen_recording",
            Some("screen_recording"),
        ),
        ("video/quicktime", "selfie", None),
    ];
    for (n, (mime, mode, kept)) in cases.into_iter().enumerate() {
        let id = Uuid::new_v4().to_string();
        api.upload(
            &lucas,
            &id,
            &random_bytes(300 + n),
            mime,
            json!({ "takenAt": 1_795_443_730_000_i64, "captureMode": mode }),
        )
        .await;
        let asset = api.get(&format!("/api/v1/assets/{id}"), &lucas).await.body;
        assert_eq!(asset["captureMode"].as_str(), kept, "{mime} {mode}");
    }
    api.stop().await;
}
