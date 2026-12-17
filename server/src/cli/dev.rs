//! `halden dev`: tools for working on Halden itself, not for running it.
//!
//! `halden dev dup-eval <folder>` measures duplicate finding: from the photos in the folder it
//! makes the copies a messenger sends on, screenshots of them in an app and another shot of
//! the same scene, then finds candidates and compares them as the server does, and says how
//! many duplicates it found (recall) and how often it was wrong (precision).

use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use clap::{Args, Subcommand};
use image::RgbImage;

use crate::{
    ai::{embed, onnx::Sessions},
    library::duplicates::{
        look::{self, Look},
        matching::{self, Limits, Side},
        points, store, testing,
    },
};

#[derive(Subcommand)]
pub enum DevCommand {
    /// Measure duplicate finding on the photos in a folder.
    DupEval(DupEvalArgs),
}

#[derive(Args)]
pub struct DupEvalArgs {
    /// Folder with photos (JPEG or PNG)
    pub folder: PathBuf,
    /// Use at most this many photos
    #[arg(long, default_value_t = 100)]
    pub photos: usize,
    /// Folder with siglip2-b32/visual.onnx: candidates also by search vector, as the server
    /// does when it has a search model
    #[arg(long)]
    pub models: Option<PathBuf>,
    /// Write the pictures of every mistake here
    #[arg(long)]
    pub keep: Option<PathBuf>,
    /// Only photos whose file name contains this
    #[arg(long)]
    pub only: Option<String>,
}

pub async fn run(command: DevCommand) -> Result<()> {
    match command {
        DevCommand::DupEval(args) => tokio::task::spawn_blocking(move || dup_eval(&args)).await?,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Original,
    Copy,
    Screenshot,
    SharedScreenshot,
    AnotherShot,
    /// A second other shot: two shots against each other.
    SecondShot,
    /// Another shot, out of focus.
    BlurredShot,
    // Edited copies, compared with the original, the first copy and the other shots only.
    Crop90,
    Crop70,
    Crop50,
    Crop30,
    CropSquare,
    CropSent,
    Straightened,
    Filtered,
    Sticker,
}

impl Kind {
    fn edited(self) -> bool {
        matches!(
            self,
            Self::Crop90
                | Self::Crop70
                | Self::Crop50
                | Self::Crop30
                | Self::CropSquare
                | Self::CropSent
                | Self::Straightened
                | Self::Filtered
                | Self::Sticker
        )
    }

    /// A shot of its own, not a copy.
    fn shot(self) -> bool {
        matches!(
            self,
            Self::AnotherShot | Self::SecondShot | Self::BlurredShot
        )
    }

    /// When the camera took it, as its file would say: the original and the other shots are
    /// camera files a few seconds apart; copies and screenshots carry no camera time.
    fn camera_time(self) -> Option<i64> {
        match self {
            Self::Original => Some(0),
            Self::AnotherShot => Some(3_000),
            Self::SecondShot => Some(6_000),
            Self::BlurredShot => Some(9_000),
            _ => None,
        }
    }
}

struct Picture {
    name: String,
    source: usize,
    kind: Kind,
    image: RgbImage,
    gray: image::GrayImage,
    look: Look,
    vector: Option<Vec<f32>>,
    /// Where the photo really is in a screenshot (pixels).
    truth: Option<look::Rect>,
}

impl Picture {
    fn screenshot(&self) -> bool {
        matches!(self.kind, Kind::Screenshot | Kind::SharedScreenshot)
    }

    fn side(&self) -> Side<'_> {
        let (w, h) = (
            f64::from(self.image.width()),
            f64::from(self.image.height()),
        );
        Side {
            gray: &self.gray,
            rect: self.look.rect.scaled(w, h),
            screenshot: self.screenshot(),
            region: self.look.region,
            points: &self.look.points,
        }
    }
}

/// The same picture: same source, and neither is another shot.
fn duplicates(a: &Picture, b: &Picture) -> bool {
    a.source == b.source && !a.kind.shot() && !b.kind.shot()
}

fn percentile(values: &mut [f32], p: f64) -> f32 {
    if values.is_empty() {
        return f32::NAN;
    }
    values.sort_by(f32::total_cmp);
    values[((values.len() - 1) as f64 * p).round() as usize]
}

fn dup_eval(args: &DupEvalArgs) -> Result<()> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(&args.folder)
        .with_context(|| format!("can't read {}", args.folder.display()))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png"))
        })
        .collect();
    files.sort();
    if let Some(only) = &args.only {
        files.retain(|f| f.to_string_lossy().contains(only.as_str()));
    }
    files.truncate(args.photos);
    println!("{} photos from {}", files.len(), args.folder.display());

    let visual = match &args.models {
        Some(dir) => {
            let sessions = Sessions::default();
            let session = sessions.get(&dir.join("siglip2-b32").join("visual.onnx"), 4)?;
            Some((session, embed::spec("siglip2-b32").context("no spec")?))
        }
        None => None,
    };

    // The pictures: each photo, its copies, screenshots and another shot.
    let started = Instant::now();
    let mut pictures: Vec<Picture> = Vec::new();
    let mut look_time = Duration::ZERO;
    for (source, file) in files.iter().enumerate() {
        let original = image::open(file)?.to_rgb8();
        let long = f64::from(original.width().max(original.height()));
        let seed = source as u64 * 100;
        let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("photo");
        let mut made: Vec<(String, Kind, RgbImage, Option<look::Rect>)> =
            vec![(stem.into(), Kind::Original, original.clone(), None)];
        for (k, (share, quality, cut)) in [(0.78, 80u8, 0.01), (0.625, 70, 0.03), (0.5, 60, 0.05)]
            .into_iter()
            .enumerate()
        {
            let copy = testing::messenger_copy(
                &original,
                (long * share) as u32,
                quality,
                cut,
                seed + k as u64,
            );
            made.push((format!("{stem}-copy{k}"), Kind::Copy, copy, None));
        }
        // A phone screen as wide as the photo is long: the app shows it at its size or smaller,
        // never blown up (a phone shows a 12-megapixel photo much smaller than it is).
        let screen_w = original.width().max(original.height());
        let screen_h = screen_w * 2556 / 1179;
        let screen = testing::screenshot(&original, screen_w, screen_h, source % 2 == 1, seed + 10);
        let shared = image::imageops::resize(
            &screen.image,
            screen_w / 2,
            screen_h / 2,
            image::imageops::FilterType::Triangle,
        );
        let shared = testing::messenger_copy(&shared, screen_h, 70, 0.0, seed + 11);
        let half = screen.photo.scaled(
            f64::from(screen_w / 2) / f64::from(screen_w),
            f64::from(screen_h / 2) / f64::from(screen_h),
        );
        made.push((
            format!("{stem}-screen"),
            Kind::Screenshot,
            screen.image,
            Some(screen.photo),
        ));
        made.push((
            format!("{stem}-screen-shared"),
            Kind::SharedScreenshot,
            shared,
            Some(half),
        ));
        made.push((
            format!("{stem}-shot"),
            Kind::AnotherShot,
            testing::another_shot(&original, seed + 12),
            None,
        ));
        made.push((
            format!("{stem}-shot2"),
            Kind::SecondShot,
            testing::another_shot(&original, seed + 13),
            None,
        ));
        // Out of focus: blurred as much as 2 to 4 pixels of a 640-pixel photo.
        let sigma = (2.0 + (source % 3) as f32) * long as f32 / 640.0;
        made.push((
            format!("{stem}-blurred"),
            Kind::BlurredShot,
            image::imageops::blur(&testing::another_shot(&original, seed + 14), sigma),
            None,
        ));
        let cut = |share, aspect, k| testing::cut_out_of(&original, share, aspect, seed + k);
        for (name, kind, image) in [
            ("crop90", Kind::Crop90, cut(0.9, None, 20)),
            ("crop70", Kind::Crop70, cut(0.7, None, 21)),
            ("crop50", Kind::Crop50, cut(0.5, None, 22)),
            ("crop30", Kind::Crop30, cut(0.3, None, 23)),
            ("square", Kind::CropSquare, cut(0.5, Some(1.0), 24)),
            (
                "crop-sent",
                Kind::CropSent,
                testing::messenger_copy(
                    &cut(0.5, None, 25),
                    (long * 0.6) as u32,
                    70,
                    0.0,
                    seed + 26,
                ),
            ),
            (
                "straight",
                Kind::Straightened,
                testing::straightened(&original, seed + 27),
            ),
            ("filter", Kind::Filtered, testing::filtered(&original)),
            (
                "sticker",
                Kind::Sticker,
                testing::with_sticker(&original, seed + 28),
            ),
        ] {
            made.push((format!("{stem}-{name}"), kind, image, None));
        }
        for (name, kind, image, truth) in made {
            let t = Instant::now();
            let screenshot = matches!(kind, Kind::Screenshot | Kind::SharedScreenshot);
            let look = look::look(&image, screenshot);
            look_time += t.elapsed();
            let vector = match &visual {
                Some((session, spec)) => {
                    let mut session = session.lock().map_err(|_| anyhow::anyhow!("busy"))?;
                    // The photo inside a screenshot gets its own vector, as on the server.
                    let part = if look.region {
                        let (w, h) = (f64::from(image.width()), f64::from(image.height()));
                        let r = look.rect.scaled(w, h);
                        image::imageops::crop_imm(
                            &image,
                            r.x as u32,
                            r.y as u32,
                            r.width as u32,
                            r.height as u32,
                        )
                        .to_image()
                    } else {
                        image.clone()
                    };
                    Some(embed::embed_image(&mut session, &part, spec)?)
                }
                None => None,
            };
            let gray = look::luma(&image);
            pictures.push(Picture {
                name,
                source,
                kind,
                image,
                gray,
                look,
                vector,
                truth,
            });
        }
    }
    println!(
        "{} pictures made and looked at in {:?} ({:?} per look)",
        pictures.len(),
        started.elapsed(),
        look_time / pictures.len().max(1) as u32
    );

    // Screenshots: was the photo found where it is?
    let screens: Vec<&Picture> = pictures.iter().filter(|p| p.screenshot()).collect();
    let found = screens.iter().filter(|p| p.look.region).count();
    println!("photo found in {found} of {} screenshots", screens.len());
    let mut fits: Vec<f32> = screens
        .iter()
        .filter(|p| p.look.region)
        .filter_map(|p| {
            let truth = p.truth?;
            let (w, h) = (f64::from(p.image.width()), f64::from(p.image.height()));
            let r = p.look.rect.scaled(w, h);
            let x0 = r.x.max(truth.x);
            let y0 = r.y.max(truth.y);
            let x1 = (r.x + r.width).min(truth.x + truth.width);
            let y1 = (r.y + r.height).min(truth.y + truth.height);
            let inter = (x1 - x0).max(0.0) * (y1 - y0).max(0.0);
            let iou = (inter / (r.area() + truth.area() - inter)) as f32;
            if iou < 0.9 {
                println!("  {}: found {r:.0?}, really {truth:.0?}", p.name);
            }
            Some(iou)
        })
        .collect();
    println!(
        "found photos overlap the real one: lowest {:.3}, 10 % {:.3}, median {:.3}",
        percentile(&mut fits, 0.0),
        percentile(&mut fits, 0.1),
        percentile(&mut fits, 0.5)
    );
    for p in screens.iter().filter(|p| !p.look.region).take(6) {
        println!("  not found in {}", p.name);
        if let Some(dir) = &args.keep {
            let _ = std::fs::create_dir_all(dir);
            let _ = p.image.save(dir.join(format!("notfound-{}.png", p.name)));
        }
    }

    // Which pictures share points, as the server's index would say.
    let mut index = points::Index::default();
    for (i, p) in pictures.iter().enumerate() {
        index.add(&i.to_string(), &p.look.points);
    }
    let shares: Vec<std::collections::HashSet<usize>> = pictures
        .iter()
        .map(|p| {
            index
                .near(&p.look.points)
                .into_iter()
                .filter_map(|(id, _)| id.parse().ok())
                .collect()
        })
        .collect();

    // Candidates, then the comparison.
    let limits = Limits::default();
    let (mut tp, mut fp, mut fn_, mut missed_candidates) = (0usize, 0usize, 0usize, 0usize);
    let mut by_kind: std::collections::BTreeMap<String, (usize, usize)> = Default::default();
    let mut compared = 0usize;
    let mut compare_time = Duration::ZERO;
    let (mut same_ncc, mut same_ssim, mut same_detail, mut same_cover) =
        (vec![], vec![], vec![], vec![]);
    let (mut same_drift, mut shot_drift) = (vec![], vec![]);
    let mut worst_others: Vec<(f32, String, matching::Verdict)> = Vec::new();
    let (mut hash_distances, mut other_distances) = (Vec::new(), Vec::new());
    let mut detail_by_kind: std::collections::BTreeMap<String, Vec<f32>> = Default::default();
    let mut hash_by_kind: std::collections::BTreeMap<String, Vec<f32>> = Default::default();
    // Pairs of one photo (duplicates and shots), to see how sharp each kind stays.
    let mut same_source: Vec<(String, bool, matching::Verdict)> = Vec::new();
    // Of the pairs called the same: whether they are and their drift, to choose the limit.
    let mut called: Vec<(bool, f32)> = Vec::new();
    // Edited copies of one photo are only tried against what they were made from and the other
    // shots (every pair would take too long and says nothing new).
    let near = |p: &Picture| {
        matches!(p.kind, Kind::Original) || p.name.ends_with("-copy0") || p.kind.shot()
    };
    let pairs: Vec<(usize, usize)> = (0..pictures.len())
        .flat_map(|i| (i + 1..pictures.len()).map(move |j| (i, j)))
        .filter(|&(i, j)| {
            let (a, b) = (&pictures[i], &pictures[j]);
            a.source != b.source
                || !((a.kind.edited() && !near(b)) || (b.kind.edited() && !near(a)))
        })
        .collect();
    // As on the server: what would be a candidate (camera files seconds apart are two shots).
    let candidate = |i: usize, j: usize| {
        let (a, b) = (&pictures[i], &pictures[j]);
        let by_hash = look::distance(a.look.phash, b.look.phash) <= 12;
        let by_vector = match (&a.vector, &b.vector) {
            (Some(x), Some(y)) => {
                let cos: f32 = x.iter().zip(y).map(|(p, q)| p * q).sum();
                cos >= if a.screenshot() || b.screenshot() {
                    0.8
                } else {
                    0.85
                }
            }
            _ => false,
        };
        // As on the server: camera files seconds apart are two shots, never compared.
        let by_points = shares[i].contains(&j) || shares[j].contains(&i);
        (by_hash || by_vector || by_points)
            && !store::two_shots(a.kind.camera_time(), b.kind.camera_time())
    };
    // The comparisons, on every core.
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let mut verdicts: Vec<Option<(matching::Verdict, Duration)>> = vec![None; pairs.len()];
    let size = pairs.len().div_ceil(threads * 64).max(1);
    let work = std::sync::Mutex::new(pairs.chunks(size).zip(verdicts.chunks_mut(size)));
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some((todo, done)) = work.lock().ok().and_then(|mut w| w.next()) {
                    for (&(i, j), slot) in todo.iter().zip(done) {
                        if candidate(i, j) {
                            let t = Instant::now();
                            let verdict = matching::compare(
                                &pictures[i].side(),
                                &pictures[j].side(),
                                &limits,
                            );
                            *slot = Some((verdict, t.elapsed()));
                        }
                    }
                }
            });
        }
    });
    for (&(i, j), verdict) in pairs.iter().zip(verdicts) {
        let (a, b) = (&pictures[i], &pictures[j]);
        let truth = duplicates(a, b);
        let pair_kind = {
            let mut kinds = [format!("{:?}", a.kind), format!("{:?}", b.kind)];
            kinds.sort();
            kinds.join("+")
        };

        if truth {
            hash_by_kind
                .entry(pair_kind.clone())
                .or_default()
                .push(look::distance(a.look.phash, b.look.phash) as f32);
            hash_distances.push(look::distance(a.look.phash, b.look.phash) as f32);
        } else {
            other_distances.push(look::distance(a.look.phash, b.look.phash) as f32);
        }
        let Some((verdict, took)) = verdict else {
            if truth {
                fn_ += 1;
                missed_candidates += 1;
                by_kind.entry(pair_kind).or_default().1 += 1;
            }
            continue;
        };
        compare_time += took;
        if verdict.same {
            called.push((truth, verdict.drift));
        }
        compared += 1;
        let entry = by_kind.entry(pair_kind.clone()).or_default();
        match (truth, verdict.same) {
            (true, true) => {
                tp += 1;
                entry.0 += 1;
            }
            (true, false) => {
                fn_ += 1;
                entry.1 += 1;
                println!("  missed {} + {}: {verdict:.3?}", a.name, b.name);
                keep(args, "missed", a, b);
            }
            (false, true) => {
                fp += 1;
                println!("  WRONG {} + {}: {verdict:.3?}", a.name, b.name);
                keep(args, "wrong", a, b);
            }
            (false, false) => {}
        }
        if truth {
            detail_by_kind
                .entry(pair_kind.clone())
                .or_default()
                .push(verdict.detail);
            same_ncc.push(verdict.ncc);
            same_ssim.push(verdict.ssim);
            same_detail.push(verdict.detail);
            same_cover.push(verdict.overlap_a.min(verdict.overlap_b));
            same_drift.push(verdict.drift);
        }
        if a.source == b.source {
            same_source.push((pair_kind.clone(), truth, verdict));
        }
        if !truth {
            if a.source == b.source {
                shot_drift.push(verdict.drift);
            }
            worst_others.push((
                verdict.ncc.min(verdict.ssim + 0.1),
                format!("{} + {}", a.name, b.name),
                verdict,
            ));
        }
    }
    for limit in [0.0012, 0.0015, 0.0018, 0.0022, 0.003, 0.006] {
        let right = called.iter().filter(|c| c.0 && c.1 <= limit).count();
        let wrong = called.iter().filter(|c| !c.0 && c.1 <= limit).count();
        println!(
            "  drift limit {limit}: precision {:.2} % ({wrong} wrong), recall {:.2} %",
            100.0 * right as f64 / (right + wrong).max(1) as f64,
            100.0 * right as f64 / (tp + fn_).max(1) as f64
        );
    }
    let precision = tp as f64 / (tp + fp).max(1) as f64;
    let recall = tp as f64 / (tp + fn_).max(1) as f64;
    println!(
        "\n{compared} pairs compared ({:?} each); {missed_candidates} duplicates were never candidates",
        compare_time / compared.max(1) as u32
    );
    println!(
        "precision {:.2} % ({fp} wrong), recall {:.2} % ({fn_} missed of {})",
        precision * 100.0,
        recall * 100.0,
        tp + fn_
    );
    for (kind, (found, missed)) in &by_kind {
        if found + missed > 0 {
            println!("  {kind}: found {found} of {}", found + missed);
        }
    }
    println!(
        "duplicates, 1st percentile: correlation {:.3}, SSIM {:.3}, detail {:.3}, covered {:.3}",
        percentile(&mut same_ncc, 0.01),
        percentile(&mut same_ssim, 0.01),
        percentile(&mut same_detail, 0.01),
        percentile(&mut same_cover, 0.01)
    );
    println!(
        "drift of duplicates: 50 % {:.4}, 95 % {:.4}, 99 % {:.4}, most {:.4}; of other shots: least {:.4}, 5 % {:.4}",
        percentile(&mut same_drift, 0.5),
        percentile(&mut same_drift, 0.95),
        percentile(&mut same_drift, 0.99),
        percentile(&mut same_drift, 1.0),
        percentile(&mut shot_drift, 0.0),
        percentile(&mut shot_drift, 0.05)
    );
    for p in [0.5, 0.8, 0.9, 0.95] {
        println!(
            "fingerprint distance of duplicates at {:.0} %: {}",
            p * 100.0,
            percentile(&mut hash_distances, p)
        );
    }
    for p in [0.0001, 0.001, 0.01] {
        println!(
            "fingerprint distance of others at {:.2} %: {}",
            p * 100.0,
            percentile(&mut other_distances, p)
        );
    }
    for (kind, values) in &mut hash_by_kind {
        println!(
            "  fingerprint {kind}: median {}, 90 % {}",
            percentile(values, 0.5),
            percentile(values, 0.9)
        );
    }
    let mut drift_by_kind: std::collections::BTreeMap<String, Vec<f32>> = Default::default();
    for (kind, truth, v) in &same_source {
        let which = if *truth { "duplicates" } else { "shots" };
        drift_by_kind
            .entry(format!("{kind} ({which})"))
            .or_default()
            .push(v.drift);
    }
    for (kind, values) in &mut drift_by_kind {
        println!(
            "  drift {kind}: 5 % {:.4}, median {:.4}, 95 % {:.4}, most {:.4}",
            percentile(values, 0.05),
            percentile(values, 0.5),
            percentile(values, 0.95),
            percentile(values, 1.0)
        );
    }
    for (kind, values) in &mut detail_by_kind {
        println!(
            "  detail {kind}: lowest {:.3}, 5 % {:.3}",
            percentile(values, 0.0),
            percentile(values, 0.05)
        );
    }
    // How sharp each kind of pair stays: duplicates (lowest) and shots that pass everything else.
    let mut kinds: Vec<&String> = same_source.iter().map(|(k, _, _)| k).collect();
    kinds.sort();
    kinds.dedup();
    let passes_but_sharpness = |v: &matching::Verdict| {
        let mut loose = limits;
        loose.sharpness = 0.0;
        v.ncc >= loose.ncc
            && v.ssim >= loose.ssim
            && v.detail >= loose.detail
            && v.drift <= loose.drift
            && v.overlap_a.max(v.overlap_b) >= loose.overlap
    };
    for kind in kinds {
        let mut same: Vec<f32> = same_source
            .iter()
            .filter(|(k, t, _)| k == kind && *t)
            .map(|(_, _, v)| v.sharpness)
            .collect();
        let mut shots: Vec<f32> = same_source
            .iter()
            .filter(|(k, t, v)| k == kind && !*t && passes_but_sharpness(v))
            .map(|(_, _, v)| v.sharpness)
            .collect();
        if !same.is_empty() {
            println!(
                "  sharpness {kind} (duplicates): lowest {:.3}, 0.5 % {:.3}, 2 % {:.3}",
                percentile(&mut same, 0.0),
                percentile(&mut same, 0.005),
                percentile(&mut same, 0.02)
            );
        }
        if !shots.is_empty() {
            println!(
                "  sharpness {kind} (shots passing all else: {}): median {:.3}, highest {:.3}",
                shots.len(),
                percentile(&mut shots, 0.5),
                percentile(&mut shots, 1.0)
            );
        }
    }
    worst_others.sort_by(|x, y| y.0.total_cmp(&x.0));
    println!("closest pairs that are not duplicates:");
    for (_, names, v) in worst_others.iter().take(8) {
        println!("  {names}: {v:.3?}");
    }
    Ok(())
}

fn keep(args: &DupEvalArgs, what: &str, a: &Picture, b: &Picture) {
    let Some(dir) = &args.keep else { return };
    let _ = std::fs::create_dir_all(dir);
    for p in [a, b] {
        let _ = p.image.save(dir.join(format!("{what}-{}.png", p.name)));
    }
}
