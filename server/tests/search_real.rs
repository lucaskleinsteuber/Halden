//! Search through the whole server with the real models (not in CI: they are big): photos are
//! uploaded with their previews, the background worker makes them searchable with SigLIP 2 and
//! reads their text with PP-OCRv5, and the search API finds them by plain words and by the text.
//!
//! Needs `HALDEN_ONNXRUNTIME`, `HALDEN_TEST_MODELS` (with `siglip2-b32/` and `ppocr/`, see
//! `search_quality.rs` and `ai::ocr`), `HALDEN_SEARCH_EVAL` (the COCO set) and `HALDEN_TEST_OCR`
//! (`straight.png` and `photo.png`, the rendered text pictures).

mod common;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use common::{Api, LUCAS_PASSWORD, iphone};
use halden::{
    accounts::Role,
    ai::{
        catalog::{self, Role as FileRole},
        store::{Installed, InstalledFile},
    },
};
use serde_json::{Value, json};
use uuid::Uuid;

/// Installs a catalogue model from files already on this machine: links them into the models
/// folder under the catalogue's names and writes the manifest a finished download leaves.
fn install(models_dir: &Path, id: &str, files: &[(FileRole, PathBuf)]) {
    let model = catalog::find(id).unwrap();
    let dir = models_dir.join(id);
    std::fs::create_dir_all(&dir).unwrap();
    let mut installed = Vec::new();
    for wanted in model.files {
        let (_, source) = files.iter().find(|(role, _)| *role == wanted.role).unwrap();
        std::os::unix::fs::symlink(source, dir.join(wanted.name)).unwrap();
        installed.push(InstalledFile {
            role: wanted.role,
            name: wanted.name.to_owned(),
            sha256: wanted.sha256.to_owned(),
            bytes: std::fs::metadata(source).unwrap().len(),
        });
    }
    let manifest = Installed {
        id: id.to_owned(),
        task: model.task,
        name: model.name.to_owned(),
        format: model.format,
        files: installed,
        custom: false,
        installed_at: 0,
    };
    std::fs::write(
        dir.join("halden-model.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
}

fn jpeg_of(png: &[u8]) -> Vec<u8> {
    let image = image::load_from_memory(png).unwrap().to_rgb8();
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image)
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .unwrap();
    out.into_inner()
}

async fn upload(api: &Api, token: &str, data: &[u8], mime: &str, metadata: Value) -> String {
    let id = Uuid::new_v4().to_string();
    api.upload(token, &id, data, mime, metadata).await;
    let preview = if mime == "image/png" {
        jpeg_of(data)
    } else {
        data.to_vec()
    };
    let sent = api.put_derived(token, &id, "preview", &preview).await;
    assert_eq!(sent.status, 200, "{:?}", sent.body);
    id
}

#[tokio::test]
async fn the_server_finds_photos_with_the_real_models() {
    let (Some(models), Some(set), Some(ocr)) = (
        std::env::var_os("HALDEN_TEST_MODELS").map(PathBuf::from),
        std::env::var_os("HALDEN_SEARCH_EVAL").map(PathBuf::from),
        std::env::var_os("HALDEN_TEST_OCR").map(PathBuf::from),
    ) else {
        return;
    };
    let models_dir = tempfile::tempdir().unwrap();
    let siglip = models.join("siglip2-b32");
    install(
        models_dir.path(),
        "siglip2-b32",
        &[
            (FileRole::Main, siglip.join("visual.onnx")),
            (FileRole::TextEncoder, siglip.join("textual.onnx")),
            (FileRole::Tokenizer, siglip.join("tokenizer.json")),
        ],
    );
    let ppocr = models.join("ppocr");
    install(
        models_dir.path(),
        "ppocr-v5-latin",
        &[
            (FileRole::Main, ppocr.join("det.onnx")),
            (FileRole::Second, ppocr.join("rec.onnx")),
            (FileRole::Dictionary, ppocr.join("rec.yml")),
        ],
    );
    let dir = models_dir.path().to_owned();
    let api = Api::start_with(move |config| config.ai.models_dir = Some(dir)).await;
    api.add_user("lucas", LUCAS_PASSWORD, Role::Owner).await;
    let lucas = api.token("lucas", LUCAS_PASSWORD, iphone()).await;

    // One COCO photo of each, and two pictures with text.
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string(set.join("set.json")).unwrap()).unwrap();
    let mut photos = std::collections::HashMap::new();
    for category in ["dog", "pizza", "bus", "giraffe", "laptop"] {
        let image = data["images"]
            .as_array()
            .unwrap()
            .iter()
            .find(|image| image["category"] == category)
            .unwrap();
        let bytes =
            std::fs::read(set.join("images").join(image["file"].as_str().unwrap())).unwrap();
        let id = upload(&api, &lucas, &bytes, "image/jpeg", json!({})).await;
        photos.insert(category, id);
    }
    let receipt = upload(
        &api,
        &lucas,
        &std::fs::read(ocr.join("straight.png")).unwrap(),
        "image/png",
        json!({ "captureMode": "screenshot" }),
    )
    .await;
    let sign = upload(
        &api,
        &lucas,
        &std::fs::read(ocr.join("photo.png")).unwrap(),
        "image/png",
        json!({}),
    )
    .await;

    let started = Instant::now();
    loop {
        let status = api.get("/api/v1/search/status", &lucas).await.body;
        if status["total"] == 7 && status["searchable"] == 7 && status["textDone"] == 7 {
            assert_eq!(status["model"], "siglip2-b32", "{status}");
            assert_eq!(status["textModel"], "ppocr-v5-latin", "{status}");
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(300),
            "not searchable in time: {status}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    eprintln!("7 photos searchable in {:?}", started.elapsed());
    let pool = api.pool().await;
    let marks: Vec<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT id, search_model, text_model FROM assets")
            .fetch_all(pool.read())
            .await
            .unwrap();
    let (vectors,): (i64,) = sqlx::query_as("SELECT count(*) FROM asset_vectors")
        .fetch_one(pool.read())
        .await
        .unwrap();
    assert_eq!(vectors, 7, "every photo has a search vector: {marks:?}");

    let first = |query: &'static str| {
        let api = &api;
        let lucas = &lucas;
        async move {
            let started = Instant::now();
            let found = api
                .post("/api/v1/search", Some(lucas), json!({ "q": query }))
                .await;
            assert_eq!(found.status, 200, "{query}: {:?}", found.body);
            eprintln!("{query:?}: {:?} in {:?}", found.body, started.elapsed());
            found.body["results"][0].clone()
        }
    };
    for (query, category) in [
        ("dog on a leash", "dog"),
        ("a slice of pizza", "pizza"),
        ("a red double decker bus", "bus"),
        ("giraffes in the wild", "giraffe"),
        ("a laptop on a desk", "laptop"),
    ] {
        assert_eq!(
            first(query).await["id"],
            photos[category].as_str(),
            "{query}"
        );
    }
    // Nobody works at the laptop and there is no snow: nothing is found rather than the closest.
    assert_eq!(first("someone working on a computer").await, Value::Null);
    assert_eq!(first("a snowy mountain").await, Value::Null);
    let bill = first("rechnung").await;
    assert_eq!(bill["id"], receipt.as_str());
    assert_eq!(bill["text"], "Stromrechnung Dezember");
    assert_eq!(first("invoice").await["id"], receipt.as_str());
    assert_eq!(first("Öffnungszeiten").await["id"], sign.as_str());
    assert_eq!(first("\"84,50 EUR\"").await["id"], receipt.as_str());
    api.stop().await;
}
