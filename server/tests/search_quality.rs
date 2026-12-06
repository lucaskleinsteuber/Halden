//! How good search is with the real models, on a test set (not in CI: the models are big).
//!
//! `HALDEN_TEST_MODELS=<folder>` holds `siglip2-b32/` and `clip-b32/` (visual.onnx, textual.onnx,
//! tokenizer.json, as Immich ships them); `HALDEN_SEARCH_EVAL=<folder>` holds `set.json` (images
//! with their categories, queries with the images that match) and `images/`. For each model it
//! prints the share of right photos among the first ten per query, and the score that best
//! separates matches from the rest (what `Spec::min_score` is set from).
//!
//! With `golden/<model>/<id>.f32` in the set (made by `Local/tools/golden-preprocess.py` the way
//! OpenCLIP prepares pictures), it also checks that Halden prepares pictures the same way: the
//! vectors of both inputs must agree (cosine at least 0.999).

use std::{collections::HashSet, path::PathBuf};

use halden::{
    ai::{embed, onnx::Sessions},
    library::search::Threshold,
};
use ort::value::Tensor;
use serde_json::Value;

/// One search: every photo's score and id, best first, and the ids of the right photos.
type Ranking = (Vec<(f32, i64)>, HashSet<i64>);

fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[test]
fn search_finds_the_right_photos() {
    let (Some(models), Some(set)) = (
        std::env::var_os("HALDEN_TEST_MODELS").map(PathBuf::from),
        std::env::var_os("HALDEN_SEARCH_EVAL").map(PathBuf::from),
    ) else {
        return;
    };
    let wanted: Option<String> = std::env::var("HALDEN_SEARCH_MODEL").ok();
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string(set.join("set.json")).unwrap()).unwrap();
    let images = data["images"].as_array().unwrap();
    let queries = data["queries"].as_array().unwrap();
    let sessions = Sessions::default();
    for model in ["siglip2-b32", "clip-b32"] {
        if wanted.as_deref().is_some_and(|w| w != model) {
            continue;
        }
        let spec = embed::spec(model).unwrap();
        let dir = models.join(model);
        let visual = sessions.get(&dir.join("visual.onnx"), 4).unwrap();
        let textual = sessions.get(&dir.join("textual.onnx"), 4).unwrap();
        let tokens = sessions
            .tokens(&dir.join("tokenizer.json"), spec, false)
            .unwrap();
        let started = std::time::Instant::now();
        let vectors: Vec<(i64, Vec<f32>)> = images
            .iter()
            .map(|image| {
                let rgb = image::open(set.join("images").join(image["file"].as_str().unwrap()))
                    .unwrap()
                    .to_rgb8();
                let vector = embed::embed_image(&mut visual.lock().unwrap(), &rgb, &spec).unwrap();
                (image["id"].as_i64().unwrap(), vector)
            })
            .collect();
        let per_photo = started.elapsed() / images.len() as u32;
        let mut precision_sum = 0.0;
        let mut asked = 0usize;
        // Per search: every photo's score, best first, and which ones are right.
        let mut rankings: Vec<Ranking> = Vec::new();
        let mut matches = Vec::new();
        let mut others = Vec::new();
        for query in queries {
            let text = query["text"].as_str().unwrap();
            let relevant: HashSet<i64> = query["relevant"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap())
                .collect();
            if relevant.is_empty() {
                continue;
            }
            asked += 1;
            let words = embed::embed_text(&mut textual.lock().unwrap(), &tokens, text).unwrap();
            let mut scored: Vec<(f32, i64)> = vectors
                .iter()
                .map(|(id, vector)| (dot(vector, &words), *id))
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (score, id) in &scored {
                if relevant.contains(id) {
                    matches.push(*score);
                } else {
                    others.push(*score);
                }
            }
            let top = 10.min(relevant.len());
            let right = scored[..top]
                .iter()
                .filter(|(_, id)| relevant.contains(id))
                .count();
            let precision = right as f64 / top as f64;
            precision_sum += precision;
            if precision < 0.8 {
                eprintln!("  {model}: {text:?}: {right} of {top} right");
            }
            rankings.push((scored, relevant));
        }
        let precision = precision_sum / asked.max(1) as f64;
        // The score that best separates matches from the rest (most pairs on the right side).
        matches.sort_by(f32::total_cmp);
        others.sort_by(f32::total_cmp);
        let mut best = (0.0f32, 0usize);
        for step in 0..400 {
            let threshold = -0.1 + step as f32 * 0.001;
            let kept = matches.len() - matches.partition_point(|s| *s < threshold);
            let dropped = others.partition_point(|s| *s < threshold);
            if kept + dropped > best.1 {
                best = (threshold, kept + dropped);
            }
        }
        let recall_at = |t: f32| {
            (matches.len() - matches.partition_point(|s| *s < t)) as f64 / matches.len() as f64
        };
        let false_at = |t: f32| {
            (others.len() - others.partition_point(|s| *s < t)) as f64 / others.len() as f64
        };
        eprintln!(
            "{model}: right among the first ten {:.1} %, {per_photo:?} per photo; \
             best threshold {:.3} (keeps {:.0} % of matches, lets in {:.1} % of others); \
             at min_score {:.3}: keeps {:.0} %, lets in {:.1} %",
            precision * 100.0,
            best.0,
            recall_at(best.0) * 100.0,
            false_at(best.0) * 100.0,
            spec.min_score,
            recall_at(spec.min_score) * 100.0,
            false_at(spec.min_score) * 100.0,
        );
        // Around the best threshold, to choose between finding more and letting in less.
        for step in -4..=4 {
            let t = best.0 + step as f32 * 0.005;
            eprintln!(
                "    {t:.3}: keeps {:.0} %, lets in {:.1} %",
                recall_at(t) * 100.0,
                false_at(t) * 100.0
            );
        }
        // The rule search uses (`Threshold`): what it keeps when the right photos are there, and
        // how many photos a search finds when none of them is (all right ones taken out).
        let rule = |floor: f32| {
            let threshold = Threshold {
                min: spec.min_score,
                floor,
            };
            let (mut kept, mut right, mut wrong, mut others, mut junk, mut empty) =
                (0, 0, 0, 0, 0, 0);
            for (scored, relevant) in &rankings {
                let cutoff = threshold.cutoff(scored[0].0.max(floor));
                // The right photos are there, but the search shows none of them.
                empty += usize::from(
                    !scored
                        .iter()
                        .any(|(score, id)| *score >= cutoff && relevant.contains(id)),
                );
                for (score, id) in scored {
                    if relevant.contains(id) {
                        right += 1;
                        kept += usize::from(*score >= cutoff);
                    } else {
                        others += 1;
                        wrong += usize::from(*score >= cutoff);
                    }
                }
                let without: Vec<f32> = scored
                    .iter()
                    .filter(|(_, id)| !relevant.contains(id))
                    .map(|(score, _)| *score)
                    .collect();
                if without[0] >= floor {
                    let cutoff = threshold.cutoff(without[0]);
                    junk += without.iter().filter(|s| **s >= cutoff).count();
                }
            }
            (
                kept as f64 / right as f64,
                wrong as f64 / others as f64,
                junk as f64 / rankings.len() as f64,
                empty,
            )
        };
        for step in 0..=5 {
            let floor = spec.min_score - step as f32 * 0.005;
            let (kept, wrong, junk, empty) = rule(floor);
            eprintln!(
                "    near the best down to {floor:.3}{}: keeps {:.0} %, lets in {:.1} %; \
                 {empty} of {} searches show none of the right photos; \
                 with nothing to find, {junk:.1} photos per search",
                if (floor - spec.floor).abs() < 1e-4 {
                    " (chosen)"
                } else {
                    ""
                },
                kept * 100.0,
                wrong * 100.0,
                rankings.len()
            );
        }
        if model == "siglip2-b32" {
            assert!(precision >= 0.8, "SigLIP 2 should find the right photos");
            let (kept, wrong, junk, empty) = rule(spec.floor);
            assert!(kept >= 0.85 && wrong <= 0.01, "{kept} {wrong}");
            assert!(junk <= 4.0 && empty == 0, "{junk} {empty}");
        }
    }
}

#[test]
fn pictures_are_prepared_like_open_clip() {
    let (Some(models), Some(set)) = (
        std::env::var_os("HALDEN_TEST_MODELS").map(PathBuf::from),
        std::env::var_os("HALDEN_SEARCH_EVAL").map(PathBuf::from),
    ) else {
        return;
    };
    if !set.join("golden").exists() {
        return;
    }
    let data: Value =
        serde_json::from_str(&std::fs::read_to_string(set.join("set.json")).unwrap()).unwrap();
    let sessions = Sessions::default();
    for model in ["siglip2-b32", "clip-b32"] {
        let spec = embed::spec(model).unwrap();
        let visual = sessions
            .get(&models.join(model).join("visual.onnx"), 4)
            .unwrap();
        let size = spec.size as usize;
        let (mut worst, mut differences) = (1.0f32, Vec::new());
        for image in data["images"].as_array().unwrap().iter().take(20) {
            let id = image["id"].as_i64().unwrap();
            let reference: Vec<f32> =
                std::fs::read(set.join("golden").join(model).join(format!("{id}.f32")))
                    .unwrap()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| f32::from_le_bytes(*b))
                    .collect();
            let rgb = image::open(set.join("images").join(image["file"].as_str().unwrap()))
                .unwrap()
                .to_rgb8();
            let ours = embed::image_input(&rgb, &spec).unwrap();
            assert_eq!(ours.len(), reference.len());
            let mean_difference = ours
                .iter()
                .zip(&reference)
                .map(|(a, b)| (a - b).abs())
                .sum::<f32>()
                / ours.len() as f32;
            differences.push(mean_difference * spec.std[0] * 255.0);
            let embed = |input: Vec<f32>| {
                let tensor = Tensor::from_array(([1usize, 3, size, size], input)).unwrap();
                let mut session = visual.lock().unwrap();
                let outputs = session.run(ort::inputs![tensor]).unwrap();
                let mut vector = outputs[0].try_extract_tensor::<f32>().unwrap().1.to_vec();
                embed::normalize(&mut vector);
                vector
            };
            let cosine = dot(&embed(ours), &embed(reference));
            worst = worst.min(cosine);
        }
        let mean = differences.iter().sum::<f32>() / differences.len() as f32;
        eprintln!(
            "{model}: inputs differ by {mean:.2} of 255 on average; vectors agree at least {worst:.5}"
        );
        assert!(worst >= 0.999, "{model} prepares pictures differently");
    }
}
