//! Search against the real server, with stand-in models (`ai.fake_models`): a photo's vector is
//! its colour, words name colours, and the "text in a photo" is a PNG's `Halden-Text` field. The
//! real models are tested on their own (`ai::embed`, `ai::ocr`); this covers the rest: making
//! photos searchable in the background, words and text merged, quotes, filters, the trash,
//! deleting for good, and accounts kept apart.

mod common;

use std::time::{Duration, Instant};

use common::{ANNA_PASSWORD, Api, LUCAS_PASSWORD, device, iphone};
use halden::accounts::Role;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

fn jpeg(rgb: [u8; 3]) -> Vec<u8> {
    let image = image::RgbImage::from_pixel(64, 48, image::Rgb(rgb));
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .unwrap();
    out.into_inner()
}

/// A white PNG with "text" in it, as the stand-in reader sees it.
fn png_with_text(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, 4, 4);
        encoder.set_color(png::ColorType::Rgb);
        encoder
            .add_itxt_chunk("Halden-Text".into(), text.into())
            .unwrap();
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[250; 48]).unwrap();
    }
    out
}

/// Uploads a photo with its preview (what the server looks at).
async fn photo(api: &Api, token: &str, data: &[u8], mime: &str, metadata: Value) -> String {
    let id = Uuid::new_v4().to_string();
    api.upload(token, &id, data, mime, metadata).await;
    let preview = if mime == "image/png" {
        jpeg([250, 250, 250])
    } else {
        data.to_vec()
    };
    let sent = api.put_derived(token, &id, "preview", &preview).await;
    assert_eq!(sent.status, 200, "{:?}", sent.body);
    id
}

async fn wait_until_searchable(api: &Api, token: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let status = api.get("/api/v1/search/status", token).await;
        assert_eq!(status.status, 200, "{:?}", status.body);
        let body = status.body;
        if body["total"] == body["searchable"] && body["total"] == body["textDone"] {
            return body;
        }
        assert!(Instant::now() < deadline, "not searchable in time: {body}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

async fn search(api: &Api, token: &str, query: Value) -> Vec<String> {
    let found = api.post("/api/v1/search", Some(token), query.clone()).await;
    assert_eq!(found.status, 200, "{query}: {:?}", found.body);
    found.body["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn photos_are_found_by_words_text_and_filters() {
    let api = Api::start_with(|config| config.ai.fake_models = true).await;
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

    let cologne = json!({ "latitude": 50.9413, "longitude": 6.9583 });
    let red = photo(
        &api,
        &lucas,
        &jpeg([220, 30, 30]),
        "image/jpeg",
        json!({ "takenAt": 1_700_000_000_000i64, "location": cologne, "favorite": true }),
    )
    .await;
    let blue = photo(
        &api,
        &lucas,
        &jpeg([30, 60, 220]),
        "image/jpeg",
        json!({ "takenAt": 1_800_000_000_000i64 }),
    )
    .await;
    let receipt = photo(
        &api,
        &lucas,
        &png_with_text("Stadtwerke Köln\nStromrechnung Dezember\nBetrag 84,50 EUR"),
        "image/png",
        json!({ "takenAt": 1_750_000_000_000i64, "captureMode": "screenshot" }),
    )
    .await;
    let titled = photo(&api, &lucas, &jpeg([30, 170, 60]), "image/jpeg", json!({})).await;
    let renamed = api
        .call(
            Method::PATCH,
            &format!("/api/v1/assets/{titled}"),
            Some(&lucas),
            Some(json!({ "title": "Lake Constance" })),
        )
        .await;
    assert_eq!(renamed.status, 200, "{:?}", renamed.body);
    // Anna's red photo is hers alone.
    let annas = photo(&api, &anna, &jpeg([225, 35, 25]), "image/jpeg", json!({})).await;

    let status = wait_until_searchable(&api, &lucas).await;
    assert_eq!(status["total"], 4, "{status}");
    assert_eq!(status["enabled"], true);
    assert_eq!(status["model"], "fake-search");
    assert!(status["etaSeconds"].is_u64(), "{status}");
    wait_until_searchable(&api, &anna).await;

    // Words: what the photo shows.
    assert_eq!(
        search(&api, &lucas, json!({ "q": "red" })).await,
        [red.as_str()]
    );
    assert_eq!(
        search(&api, &lucas, json!({ "q": "a BLUE car" })).await,
        [blue.as_str()]
    );
    assert!(
        search(&api, &lucas, json!({ "q": "dog on the beach" }))
            .await
            .is_empty()
    );
    assert_eq!(
        search(&api, &anna, json!({ "q": "red" })).await,
        [annas.as_str()]
    );

    // Text in the photo: part of a word, without accents, with the line that matched.
    let found = api
        .post("/api/v1/search", Some(&lucas), json!({ "q": "rechnung" }))
        .await;
    assert_eq!(
        found.body["results"][0]["id"],
        receipt.as_str(),
        "{:?}",
        found.body
    );
    assert_eq!(found.body["results"][0]["text"], "Stromrechnung Dezember");
    assert_eq!(found.body["understood"], true);
    assert_eq!(
        search(&api, &lucas, json!({ "q": "koln" })).await,
        [receipt.as_str()]
    );
    assert!(
        search(&api, &anna, json!({ "q": "rechnung" }))
            .await
            .is_empty()
    );
    // Quotes: only in the text, all words.
    assert_eq!(
        search(&api, &lucas, json!({ "q": "\"84,50 EUR\"" })).await,
        [receipt.as_str()]
    );
    assert!(
        search(&api, &lucas, json!({ "q": "\"red\"" }))
            .await
            .is_empty()
    );
    // Titles too.
    assert_eq!(
        search(&api, &lucas, json!({ "q": "constance" })).await,
        [titled.as_str()]
    );

    // Filters, alone (newest first) and with words.
    assert_eq!(
        search(&api, &lucas, json!({ "kinds": ["screenshot"] })).await,
        [receipt.as_str()]
    );
    assert_eq!(
        search(&api, &lucas, json!({ "favorite": true })).await,
        [red.as_str()]
    );
    assert_eq!(
        search(
            &api,
            &lucas,
            json!({ "from": 1_740_000_000_000i64, "to": 1_790_000_000_000i64 })
        )
        .await,
        [receipt.as_str()]
    );
    let near_cologne = json!({ "lat": 50.94, "lon": 6.96, "radiusM": 2000.0 });
    assert_eq!(
        search(&api, &lucas, json!({ "place": near_cologne })).await,
        [red.as_str()]
    );
    assert!(
        search(&api, &lucas, json!({ "q": "blue", "place": near_cologne }))
            .await
            .is_empty()
    );
    assert_eq!(
        search(
            &api,
            &lucas,
            json!({ "q": "red blue", "kinds": ["photo"], "limit": 1 })
        )
        .await
        .len(),
        1
    );

    // People: only the photos they are in, with words too ("Anna snow").
    let pool = api.pool().await;
    let (owner,): (String,) = sqlx::query_as("SELECT user_id FROM assets WHERE id = ?")
        .bind(&red)
        .fetch_one(pool.read())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO people (id, user_id, name, created_at, updated_at) \
         VALUES ('anna', ?, 'Anna', 0, 0)",
    )
    .bind(&owner)
    .execute(pool.write())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO faces (id, asset_id, user_id, person_id, x, y, width, height, score, \
                            manual, created_at) \
         VALUES ('face-1', ?, ?, 'anna', 0.4, 0.3, 0.2, 0.2, 1.0, 1, 0)",
    )
    .bind(&red)
    .bind(&owner)
    .execute(pool.write())
    .await
    .unwrap();
    assert_eq!(
        search(&api, &lucas, json!({ "people": ["anna"] })).await,
        [red.as_str()]
    );
    assert_eq!(
        search(&api, &lucas, json!({ "q": "red", "people": ["anna"] })).await,
        [red.as_str()]
    );
    assert!(
        search(&api, &lucas, json!({ "q": "blue", "people": ["anna"] }))
            .await
            .is_empty()
    );
    assert!(
        search(&api, &anna, json!({ "people": ["anna"] }))
            .await
            .is_empty(),
        "someone else's person finds nothing of theirs"
    );

    // Bad searches are turned away.
    for bad in [
        json!({ "kinds": ["holograms"] }),
        json!({ "q": "x".repeat(501) }),
        json!({ "sort": "name" }),
        json!({ "place": { "lat": 95.0, "lon": 0.0, "radiusM": 10.0 } }),
    ] {
        let refused = api.post("/api/v1/search", Some(&lucas), bad.clone()).await;
        assert_eq!(refused.status, 422, "{bad}: {:?}", refused.body);
    }

    // In the trash: not found; back: found again; deleted for good: forgotten.
    api.post(
        "/api/v1/assets/trash",
        Some(&lucas),
        json!({ "ids": [red] }),
    )
    .await;
    assert!(search(&api, &lucas, json!({ "q": "red" })).await.is_empty());
    api.post(
        "/api/v1/assets/restore",
        Some(&lucas),
        json!({ "ids": [red] }),
    )
    .await;
    assert_eq!(
        search(&api, &lucas, json!({ "q": "red" })).await,
        [red.as_str()]
    );
    api.post(
        "/api/v1/assets/trash",
        Some(&lucas),
        json!({ "ids": [red, receipt] }),
    )
    .await;
    let deleted = api
        .post(
            "/api/v1/assets/delete",
            Some(&lucas),
            json!({ "ids": [red, receipt] }),
        )
        .await;
    assert_eq!(deleted.body["changed"], 2, "{:?}", deleted.body);
    for table in ["asset_vectors", "asset_text"] {
        let (left,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT count(*) FROM {table} WHERE asset_id IN (?, ?)"
        )))
        .bind(&red)
        .bind(&receipt)
        .fetch_one(pool.read())
        .await
        .unwrap();
        assert_eq!(left, 0, "{table} forgets photos deleted for good");
    }
    let (indexed,): (i64,) = sqlx::query_as(
        "SELECT count(*) FROM asset_text_index WHERE asset_text_index MATCH 'rechnung'",
    )
    .fetch_one(pool.read())
    .await
    .unwrap();
    assert_eq!(indexed, 0, "and the text index with them");
    assert!(
        search(&api, &lucas, json!({ "q": "rechnung" }))
            .await
            .is_empty()
    );
    let status = api.get("/api/v1/search/status", &lucas).await.body;
    assert_eq!(status["total"], 2, "{status}");
    api.stop().await;
}

/// Without a search model, words are still looked for in the text and titles, and the answer
/// says so; filters work as always.
#[tokio::test]
async fn without_a_search_model_text_and_filters_still_work() {
    let api = Api::start_with(|config| {
        config.ai.fake_models = true;
        config.ai.search = false;
    })
    .await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let receipt = photo(
        &api,
        &lucas,
        &png_with_text("INVOICE 2026"),
        "image/png",
        json!({ "favorite": true }),
    )
    .await;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let status = api.get("/api/v1/search/status", &lucas).await.body;
        assert_eq!(status["enabled"], false, "{status}");
        if status["textDone"] == 1 {
            break;
        }
        assert!(Instant::now() < deadline, "{status}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let found = api
        .post("/api/v1/search", Some(&lucas), json!({ "q": "invoice" }))
        .await;
    assert_eq!(found.body["results"][0]["id"], receipt.as_str());
    assert_eq!(found.body["understood"], false);
    assert_eq!(
        search(&api, &lucas, json!({ "favorite": true })).await,
        [receipt]
    );
    api.stop().await;
}

#[tokio::test]
async fn text_read_on_a_device_is_searched_and_replaces_the_servers() {
    let api = Api::start_with(|config| config.ai.fake_models = true).await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    api.add_user("anna", ANNA_PASSWORD, Role::Member).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let anna = api.token("anna", ANNA_PASSWORD, iphone()).await;
    let sign = photo(
        &api,
        &lucas,
        &png_with_text("OLD WORDS"),
        "image/png",
        json!({}),
    )
    .await;
    wait_until_searchable(&api, &lucas).await;

    let waiting = api.get("/api/v1/text/waiting", &lucas).await.body;
    assert_eq!(waiting["enabled"], true);
    assert_eq!(waiting["assets"], json!([sign]));
    assert_eq!(waiting["remaining"], 1);

    let path = format!("/api/v1/assets/{sign}/text");
    let line = json!({ "text": "Bakery opens at seven", "score": 0.9,
        "corners": [[0.1, 0.1], [0.9, 0.1], [0.9, 0.2], [0.1, 0.2]] });
    let body = json!({ "reader": "apple-vision-3", "lines": [line] });
    let other = api
        .call(Method::PUT, &path, Some(&anna), Some(body.clone()))
        .await;
    assert_eq!(other.status, 404, "another account's photo");
    let bad = json!({ "reader": "no good/", "lines": [] });
    let refused = api.call(Method::PUT, &path, Some(&lucas), Some(bad)).await;
    assert_eq!(refused.status, 422, "{:?}", refused.body);
    let kept = api.call(Method::PUT, &path, Some(&lucas), Some(body)).await;
    assert_eq!(kept.status, 204, "{:?}", kept.body);

    assert_eq!(
        search(&api, &lucas, json!({ "q": "\"bakery\"" })).await,
        std::slice::from_ref(&sign)
    );
    assert!(
        search(&api, &lucas, json!({ "q": "\"old words\"" }))
            .await
            .is_empty()
    );
    assert_eq!(
        api.get("/api/v1/text/waiting", &lucas).await.body["remaining"],
        0
    );
    let status = wait_until_searchable(&api, &lucas).await;
    assert_eq!(status["textDone"], 1);
    api.stop().await;
}

/// Faces a device found are grouped into people like the server's own, once.
#[tokio::test]
async fn faces_found_on_a_device_become_people() {
    let api = Api::start_with(|config| config.ai.fake_models = true).await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    api.add_user("anna", ANNA_PASSWORD, Role::Member).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;
    let anna = api.token("anna", ANNA_PASSWORD, iphone()).await;
    let first = photo(&api, &lucas, &jpeg([200, 0, 0]), "image/jpeg", json!({})).await;
    let second = photo(&api, &lucas, &jpeg([0, 200, 0]), "image/jpeg", json!({})).await;
    wait_until_searchable(&api, &lucas).await;
    let waiting = api.get("/api/v1/faces/waiting", &lucas).await.body;
    assert_eq!(waiting["remaining"], 2, "{waiting}");
    assert_eq!(waiting["model"], "yunet-sface");

    let mut embedding = vec![0.0; 128];
    embedding[0] = 1.0;
    let body = json!({ "model": "yunet-sface", "faces": [
        { "x": 0.1, "y": 0.1, "width": 0.3, "height": 0.4, "score": 0.9, "embedding": embedding }
    ] });
    let path = |id: &str| format!("/api/v1/assets/{id}/faces");
    let other = api
        .call(Method::PUT, &path(&first), Some(&anna), Some(body.clone()))
        .await;
    assert_eq!(other.status, 404, "another account's photo");
    let bad = json!({ "model": "something-else", "faces": [] });
    let refused = api
        .call(Method::PUT, &path(&first), Some(&lucas), Some(bad))
        .await;
    assert_eq!(refused.status, 422, "{:?}", refused.body);
    // Sent twice for the first photo: the second time changes nothing.
    for id in [&first, &first, &second] {
        let kept = api
            .call(Method::PUT, &path(id), Some(&lucas), Some(body.clone()))
            .await;
        assert_eq!(kept.status, 204, "{:?}", kept.body);
    }
    let people = api.get("/api/v1/people", &lucas).await.body;
    assert_eq!(people["people"].as_array().unwrap().len(), 1, "{people}");
    assert_eq!(people["people"][0]["photoCount"], 2);
    assert_eq!(
        api.get("/api/v1/faces/waiting", &lucas).await.body["remaining"],
        0
    );
    api.stop().await;
}
