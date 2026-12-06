//! Favourites against the real server: marked one at a time or many at once, sent along with an
//! upload, synced to every device, kept per account, and gone with the photo.

mod common;

use common::{ANNA_PASSWORD, Api, LUCAS_PASSWORD, device, iphone, random_bytes};
use halden::accounts::Role;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

async fn photo(api: &Api, token: &str, metadata: Value) -> (String, Value) {
    let id = Uuid::new_v4().to_string();
    let asset = api
        .upload(token, &id, &random_bytes(300), "image/heic", metadata)
        .await;
    (id, asset)
}

#[tokio::test]
async fn favourites_sync_and_stay_with_their_account() {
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

    // A favourite in Apple Photos comes up as one.
    let (a, uploaded) = photo(&api, &lucas, json!({ "favorite": true })).await;
    assert!(uploaded["favoriteAt"].is_i64(), "{uploaded}");
    let (b, plain) = photo(&api, &lucas, json!({ "favorite": false })).await;
    assert!(plain["favoriteAt"].is_null());
    let (c, _) = photo(&api, &lucas, json!({})).await;
    let since = api.get("/api/v1/sync?since=0", &lucas).await.body["nextSince"]
        .as_i64()
        .unwrap();

    let one = api
        .call(
            Method::PATCH,
            &format!("/api/v1/assets/{b}"),
            Some(&lucas),
            Some(json!({ "favorite": true })),
        )
        .await;
    assert_eq!(one.status, 200, "{:?}", one.body);
    assert!(one.body["favoriteAt"].is_i64());

    let many = api
        .post(
            "/api/v1/assets/favorite",
            Some(&lucas),
            json!({ "ids": [c, "not-a-photo"], "favorite": true }),
        )
        .await;
    assert_eq!(many.status, 200, "{:?}", many.body);
    assert_eq!(many.body["changed"], 1);

    // Other devices learn about it with the sync.
    let page = api
        .get(&format!("/api/v1/sync?since={since}"), &lucas)
        .await
        .body;
    let changed: Vec<&Value> = page["assets"].as_array().unwrap().iter().collect();
    assert_eq!(changed.len(), 2, "{page}");
    assert!(changed.iter().all(|asset| asset["favoriteAt"].is_i64()));

    // Someone else can't touch them.
    let foreign = api
        .post(
            "/api/v1/assets/favorite",
            Some(&anna),
            json!({ "ids": [a, b], "favorite": false }),
        )
        .await;
    assert_eq!(foreign.body["changed"], 0);
    let still = api.get(&format!("/api/v1/assets/{a}"), &lucas).await;
    assert!(still.body["favoriteAt"].is_i64());

    // Taken back; asking twice is fine and keeps the first time.
    let off = api
        .post(
            "/api/v1/assets/favorite",
            Some(&lucas),
            json!({ "ids": [a], "favorite": false }),
        )
        .await;
    assert_eq!(off.body["changed"], 1);
    assert!(api.get(&format!("/api/v1/assets/{a}"), &lucas).await.body["favoriteAt"].is_null());
    let first_time = api.get(&format!("/api/v1/assets/{b}"), &lucas).await.body["favoriteAt"]
        .as_i64()
        .unwrap();
    api.post(
        "/api/v1/assets/favorite",
        Some(&lucas),
        json!({ "ids": [b], "favorite": true }),
    )
    .await;
    assert_eq!(
        api.get(&format!("/api/v1/assets/{b}"), &lucas).await.body["favoriteAt"],
        first_time
    );

    // Every change is in the photo's history.
    let pool = api.pool().await;
    let (recorded,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM asset_edits WHERE field = 'favorite'")
            .fetch_one(pool.read())
            .await
            .unwrap();
    assert_eq!(recorded, 3, "b on, c on, a off");

    // Too many at once.
    let too_many: Vec<String> = (0..1001).map(|i| format!("id-{i}")).collect();
    let refused = api
        .post(
            "/api/v1/assets/favorite",
            Some(&lucas),
            json!({ "ids": too_many, "favorite": true }),
        )
        .await;
    assert_eq!(refused.status, 422);
    let wrong = api
        .post(
            "/api/v1/assets/favorite",
            Some(&lucas),
            json!({ "ids": [b], "favourite": true }),
        )
        .await;
    assert_eq!(wrong.status, 422, "unknown fields are refused");

    // Deleted for good: the tombstone doesn't remember it.
    api.post("/api/v1/assets/trash", Some(&lucas), json!({ "ids": [b] }))
        .await;
    api.post("/api/v1/assets/delete", Some(&lucas), json!({ "ids": [b] }))
        .await;
    let (left,): (Option<i64>,) = sqlx::query_as("SELECT favorite_at FROM assets WHERE id = ?")
        .bind(&b)
        .fetch_one(pool.read())
        .await
        .unwrap();
    assert_eq!(left, None);
    api.stop().await;
}
