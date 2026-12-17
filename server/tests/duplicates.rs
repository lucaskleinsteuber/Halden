//! Duplicates and similar photos against the real server: photos are looked at in the background
//! (without models: by their fingerprints; with stand-in models also by their vectors), copies
//! are found by their look whatever their dates, merging keeps the best file and gives it what
//! it lacked, "Not Duplicates" stays, a series is resolved, accounts are kept apart, and a photo
//! deleted for good leaves nothing behind.

mod common;

use std::time::{Duration, Instant};

use common::{ANNA_PASSWORD, Api, LUCAS_PASSWORD, device, iphone};
use halden::{
    accounts::Role,
    library::duplicates::{store, testing},
};
use image::RgbImage;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

fn jpeg(image: &RgbImage, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(image)
        .unwrap();
    out
}

fn png(image: &RgbImage) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

/// Uploads a photo with its preview (what the server looks at).
async fn photo(
    api: &Api,
    token: &str,
    image: &RgbImage,
    file: Option<Vec<u8>>,
    metadata: Value,
) -> String {
    let id = Uuid::new_v4().to_string();
    let preview = jpeg(image, 90);
    let (data, mime) = match file {
        Some(data) => (data, "image/png"),
        None => (preview.clone(), "image/jpeg"),
    };
    api.upload(token, &id, &data, mime, metadata).await;
    let sent = api.put_derived(token, &id, "preview", &preview).await;
    assert_eq!(sent.status, 200, "{:?}", sent.body);
    id
}

/// Waits until every photo of the account was checked.
async fn wait_until_checked(api: &Api, token: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(180);
    loop {
        let summary = api.get("/api/v1/duplicates/summary", token).await;
        assert_eq!(summary.status, 200, "{:?}", summary.body);
        if summary.body["checking"] == 0 {
            return summary.body;
        }
        assert!(
            Instant::now() < deadline,
            "not checked in time: {}",
            summary.body
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn groups(api: &Api, token: &str, kind: &str) -> Vec<Value> {
    let listed = api
        .get(&format!("/api/v1/duplicates?kind={kind}"), token)
        .await;
    assert_eq!(listed.status, 200, "{:?}", listed.body);
    listed.body["groups"].as_array().unwrap().clone()
}

fn ids(group: &Value) -> Vec<String> {
    group["photos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn count(api: &Api, sql: &'static str, id: &str) -> i64 {
    let db = api.pool().await;
    let (n,): (i64,) = sqlx::query_as(sql)
        .bind(id)
        .fetch_one(db.read())
        .await
        .unwrap();
    n
}

#[tokio::test]
async fn a_messenger_copy_is_merged_into_the_original() {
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

    let original = testing::photo(1200, 900, 3);
    let cologne = json!({ "latitude": 50.9413, "longitude": 6.9583 });
    let a = photo(
        &api,
        &lucas,
        &original,
        None,
        json!({ "takenAt": 1_700_000_000_000i64, "location": cologne }),
    )
    .await;
    // Sent on by a messenger: smaller, compressed hard, cut a little, a later date, no place.
    let copy = testing::messenger_copy(&original, 800, 60, 0.03, 4);
    let b = photo(
        &api,
        &lucas,
        &copy,
        None,
        json!({ "takenAt": 1_760_000_000_000i64 }),
    )
    .await;
    // A second shot of the same scene and an unrelated photo are no duplicates.
    let shot = testing::another_shot(&original, 5);
    let _c = photo(
        &api,
        &lucas,
        &shot,
        None,
        json!({ "takenAt": 1_700_000_005_000i64 }),
    )
    .await;
    let d = photo(
        &api,
        &lucas,
        &testing::photo(1200, 900, 99),
        None,
        json!({}),
    )
    .await;
    // Anna has the same picture: never paired with Lucas's.
    let _annas = photo(&api, &anna, &original, None, json!({})).await;

    // The copy has a title, is a favourite and in an album.
    let titled = api
        .call(
            Method::PATCH,
            &format!("/api/v1/assets/{b}"),
            Some(&lucas),
            Some(json!({ "title": "Lake at dusk" })),
        )
        .await;
    assert_eq!(titled.status, 200, "{:?}", titled.body);
    let favorite = api
        .post(
            "/api/v1/assets/favorite",
            Some(&lucas),
            json!({ "ids": [b], "favorite": true }),
        )
        .await;
    assert_eq!(favorite.status, 200);
    let album = api
        .post(
            "/api/v1/albums",
            Some(&lucas),
            json!({ "name": "Trip", "assetIds": [b] }),
        )
        .await;
    assert_eq!(album.status, 201, "{:?}", album.body);
    let album = album.body["id"].as_str().unwrap().to_owned();

    let summary = wait_until_checked(&api, &lucas).await;
    assert_eq!(summary["enabled"], true);
    assert_eq!(
        (
            summary["duplicateGroups"].clone(),
            summary["duplicatePhotos"].clone()
        ),
        (json!(1), json!(2)),
        "{summary}"
    );
    let found = groups(&api, &lucas, "duplicate").await;
    assert_eq!(found.len(), 1, "{found:?}");
    let group = &found[0];
    assert_eq!(ids(group), [a.clone(), b.clone()], "the bigger file first");
    assert_eq!(group["keep"], json!([a]));
    assert_eq!(
        group["photos"][0]["takes"],
        json!(["title", "favorite", "albums"]),
        "its own date and place stay"
    );
    assert_eq!(group["photos"][1]["takes"], json!(["date", "place"]));
    assert_eq!(group["photos"][0]["format"], "JPEG");
    wait_until_checked(&api, &anna).await;
    assert!(groups(&api, &anna, "duplicate").await.is_empty());

    // Merged: the original keeps its date and place and takes the rest; the copy is trashed.
    let merged = api
        .post(
            "/api/v1/duplicates/merge",
            Some(&lucas),
            json!({ "groups": [{ "keep": a, "copies": [b] }] }),
        )
        .await;
    assert_eq!(merged.status, 200, "{:?}", merged.body);
    assert_eq!(merged.body["merged"], 1);
    assert_eq!(merged.body["trashed"], json!([b]));
    let kept = api.get(&format!("/api/v1/assets/{a}"), &lucas).await.body;
    assert_eq!(kept["title"], "Lake at dusk");
    assert!(kept["favoriteAt"].is_i64(), "{kept}");
    assert_eq!(kept["takenAt"], 1_700_000_000_000i64);
    assert_eq!(kept["location"]["latitude"], 50.9413);
    let fields: Vec<&str> = kept["edits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["field"].as_str().unwrap())
        .collect();
    assert!(
        fields.contains(&"title") && fields.contains(&"favorite"),
        "kept in its history: {fields:?}"
    );
    let album_now = api
        .get(&format!("/api/v1/albums/{album}"), &lucas)
        .await
        .body;
    assert!(
        album_now["assetIds"]
            .as_array()
            .unwrap()
            .contains(&json!(a))
    );
    let trashed = api.get(&format!("/api/v1/assets/{b}"), &lucas).await.body;
    assert!(trashed["trashedAt"].is_i64());
    assert!(groups(&api, &lucas, "duplicate").await.is_empty());

    // Restored, the copy is offered again; "Not Duplicates" sets the two apart for good.
    let restored = api
        .post(
            "/api/v1/assets/restore",
            Some(&lucas),
            json!({ "ids": [b] }),
        )
        .await;
    assert_eq!(restored.status, 200);
    assert_eq!(groups(&api, &lucas, "duplicate").await.len(), 1);
    let dismissed = api
        .post(
            "/api/v1/duplicates/dismiss",
            Some(&lucas),
            json!({ "ids": [a, b] }),
        )
        .await;
    assert_eq!(dismissed.status, 200, "{:?}", dismissed.body);
    assert_eq!(dismissed.body["pairs"], 1);
    assert!(groups(&api, &lucas, "duplicate").await.is_empty());

    // Photos that are no duplicates are not merged; nonsense is refused.
    let refused = api
        .post(
            "/api/v1/duplicates/merge",
            Some(&lucas),
            json!({ "groups": [{ "keep": a, "copies": [d] }] }),
        )
        .await;
    assert_eq!(refused.status, 200);
    assert_eq!(
        (
            refused.body["merged"].clone(),
            refused.body["skipped"].clone()
        ),
        (json!(0), json!([a]))
    );
    let twice = api
        .post(
            "/api/v1/duplicates/merge",
            Some(&lucas),
            json!({ "groups": [{ "keep": a, "copies": [a] }] }),
        )
        .await;
    assert_eq!(twice.status, 422);

    // Deleted for good, nothing about the copy stays.
    for (path, body) in [
        ("/api/v1/assets/trash", json!({ "ids": [b] })),
        ("/api/v1/assets/delete", json!({ "ids": [b] })),
    ] {
        assert_eq!(api.post(path, Some(&lucas), body).await.status, 200);
    }
    assert_eq!(
        count(
            &api,
            "SELECT count(*) FROM asset_looks WHERE asset_id = ?",
            &b
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &api,
            "SELECT count(*) FROM duplicate_pairs WHERE a = ?1 OR b = ?1",
            &b
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &api,
            "SELECT count(*) FROM duplicate_dismissals WHERE a = ?1 OR b = ?1",
            &b
        )
        .await,
        0
    );
}

#[tokio::test]
async fn a_screenshot_of_a_photo_is_a_duplicate_and_never_kept() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let original = testing::photo(1200, 900, 21);
    let a = photo(
        &api,
        &lucas,
        &original,
        None,
        json!({ "takenAt": 1_700_000_000_000i64 }),
    )
    .await;
    let screen = testing::screenshot(&original, 1179, 2556, false, 22);
    let s = photo(
        &api,
        &lucas,
        &screen.image,
        Some(png(&screen.image)),
        json!({ "takenAt": 1_760_000_000_000i64, "captureMode": "screenshot" }),
    )
    .await;
    wait_until_checked(&api, &lucas).await;
    let found = groups(&api, &lucas, "duplicate").await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(ids(&found[0]), [a, s]);
    assert_eq!(found[0]["photos"][1]["origin"], "screenshot");
    assert_eq!(found[0]["photos"][1]["format"], "PNG");
}

#[tokio::test]
async fn a_series_offers_its_best_photo_and_keeps_its_albums() {
    let api = Api::start_with(|config| config.ai.fake_models = true).await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let scene = testing::photo(1200, 900, 31);
    let at = 1_700_000_000_000i64;
    let first = photo(
        &api,
        &lucas,
        &testing::another_shot(&scene, 1),
        None,
        json!({ "takenAt": at }),
    )
    .await;
    let blurred = image::imageops::blur(&testing::another_shot(&scene, 2), 6.0);
    let second = photo(
        &api,
        &lucas,
        &blurred,
        None,
        json!({ "takenAt": at + 5_000 }),
    )
    .await;
    let third = photo(
        &api,
        &lucas,
        &testing::another_shot(&scene, 3),
        None,
        json!({ "takenAt": at + 10_000 }),
    )
    .await;
    // The same scene a day later is another moment.
    let later = photo(
        &api,
        &lucas,
        &testing::another_shot(&scene, 4),
        None,
        json!({ "takenAt": at + 86_400_000 }),
    )
    .await;
    let album = api
        .post(
            "/api/v1/albums",
            Some(&lucas),
            json!({ "name": "Beach", "assetIds": [second] }),
        )
        .await;
    let album = album.body["id"].as_str().unwrap().to_owned();
    api.post(
        "/api/v1/assets/favorite",
        Some(&lucas),
        json!({ "ids": [second], "favorite": true }),
    )
    .await;

    let summary = wait_until_checked(&api, &lucas).await;
    assert_eq!(
        summary["duplicateGroups"], 0,
        "other shots are no duplicates: {summary}"
    );
    let series = groups(&api, &lucas, "similar").await;
    assert_eq!(series.len(), 1, "{series:?}");
    assert_eq!(
        ids(&series[0]),
        [first.clone(), second.clone(), third.clone()],
        "in time order"
    );
    assert!(!ids(&series[0]).contains(&later));
    let keep = series[0]["keep"][0].as_str().unwrap().to_owned();
    assert_ne!(keep, second, "not the blurred one");

    // Keep the best, delete the rest: it gets the album and the favourite.
    let rest: Vec<&String> = [&first, &second, &third]
        .into_iter()
        .filter(|id| **id != keep)
        .collect();
    let resolved = api
        .post(
            "/api/v1/similar/resolve",
            Some(&lucas),
            json!({ "keep": [keep], "trash": rest }),
        )
        .await;
    assert_eq!(resolved.status, 200, "{:?}", resolved.body);
    assert_eq!(resolved.body["trashed"], 2);
    let kept = api
        .get(&format!("/api/v1/assets/{keep}"), &lucas)
        .await
        .body;
    assert!(kept["favoriteAt"].is_i64());
    let album_now = api
        .get(&format!("/api/v1/albums/{album}"), &lucas)
        .await
        .body;
    assert!(
        album_now["assetIds"]
            .as_array()
            .unwrap()
            .contains(&json!(keep))
    );
    assert!(groups(&api, &lucas, "similar").await.is_empty());
}

#[tokio::test]
async fn a_part_cut_out_is_labelled_and_the_daily_search_merges_nothing() {
    let api = Api::start().await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let original = testing::photo(1600, 1200, 31);
    let part = testing::cut_out_of(&original, 0.5, Some(1.0), 32);
    // The part is newer and camera files would come first: the whole picture is still kept.
    let p = photo(
        &api,
        &lucas,
        &part,
        None,
        json!({ "takenAt": 1_700_000_000_000i64 }),
    )
    .await;
    let a = photo(
        &api,
        &lucas,
        &original,
        None,
        json!({ "takenAt": 1_760_000_000_000i64 }),
    )
    .await;
    wait_until_checked(&api, &lucas).await;
    let found = groups(&api, &lucas, "duplicate").await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["cropped"], true);
    assert_eq!(ids(&found[0]), [a.clone(), p]);
    assert_eq!(found[0]["keep"], json!([a]));

    // The daily search (here asked for, as `halden duplicates scan` does) looks again and
    // leaves every photo where it is.
    let db = api.pool().await;
    assert_eq!(store::request_scan(&db).await.unwrap(), 2);
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let (due,): (i64,) = sqlx::query_as("SELECT count(*) FROM assets WHERE scan_due = 1")
            .fetch_one(db.read())
            .await
            .unwrap();
        if due == 0 {
            break;
        }
        assert!(Instant::now() < deadline, "not searched again in time");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(groups(&api, &lucas, "duplicate").await, found);
    let (trashed,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM assets WHERE trashed_at IS NOT NULL")
            .fetch_one(db.read())
            .await
            .unwrap();
    assert_eq!(trashed, 0, "nothing is merged without being asked");
}
