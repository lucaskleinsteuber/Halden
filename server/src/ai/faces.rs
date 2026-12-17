//! Finding faces (YuNet) and telling people apart (SFace), both small, freely licensed and run
//! with ONNX Runtime. To miss fewer faces than a single pass would, the photo is searched at two
//! sizes (big faces in a small copy, small faces in a big one) and, when nothing turns up, turned
//! on its side as well. Every face is aligned by its five landmarks before it is described, so a
//! tilted head or a hat changes the description little.

use anyhow::{Result, bail};
use image::{Rgb, RgbImage, imageops::FilterType};
use ort::{session::Session, value::Tensor};

/// A face in a photo. Coordinates are fractions of the photo's width and height (0–1).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Face {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub score: f32,
    /// Eyes, nose tip, mouth corners (right eye, left eye, nose, right corner, left corner).
    #[serde(skip)]
    pub landmarks: [(f32, f32); 5],
    /// What the face looks like, 128 numbers of length 1. Compared by their dot product.
    #[serde(skip)]
    pub embedding: Vec<f32>,
}

/// How sure the finder must be.
pub const MIN_SCORE: f32 = 0.6;
/// Faces smaller than this (fraction of the shorter side) are too small to recognise anyone.
pub const MIN_SIZE: f32 = 0.025;
/// Two descriptions this similar (cosine) are the same person (SFace's own threshold is 0.363).
pub const SAME_PERSON: f32 = 0.40;

fn err(error: ort::Error) -> anyhow::Error {
    anyhow::anyhow!("{error}")
}

/// A raw detection in the pixels of the picture it was found in.
#[derive(Debug, Clone, Copy)]
struct Found {
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    score: f32,
    landmarks: [(f32, f32); 5],
}

impl Found {
    fn area(&self) -> f32 {
        (self.x2 - self.x1).max(0.0) * (self.y2 - self.y1).max(0.0)
    }

    /// How much of the smaller of the two lies inside the other.
    fn containment(&self, other: &Found) -> f32 {
        let w = (self.x2.min(other.x2) - self.x1.max(other.x1)).max(0.0);
        let h = (self.y2.min(other.y2) - self.y1.max(other.y1)).max(0.0);
        let smaller = self.area().min(other.area());
        if smaller <= 0.0 { 0.0 } else { w * h / smaller }
    }

    /// The landmarks sit like a face's: eyes side by side above the nose, the nose above the
    /// mouth, all inside the box, the eyes a sensible distance apart. Leaves, ears and patterns
    /// that only look like a face to the finder fail this.
    fn plausible(&self) -> bool {
        let [right_eye, left_eye, nose, right_mouth, left_mouth] = self.landmarks;
        let width = self.x2 - self.x1;
        let height = self.y2 - self.y1;
        if width <= 0.0 || height <= 0.0 || !(0.5..=2.0).contains(&(height / width)) {
            return false;
        }
        let inside = |(x, y): (f32, f32)| {
            x >= self.x1 - 0.05 * width
                && x <= self.x2 + 0.05 * width
                && y >= self.y1 - 0.05 * height
                && y <= self.y2 + 0.05 * height
        };
        if !self.landmarks.iter().all(|m| inside(*m)) {
            return false;
        }
        let eyes = ((left_eye.0 - right_eye.0).powi(2) + (left_eye.1 - right_eye.1).powi(2)).sqrt();
        let eye_y = (left_eye.1 + right_eye.1) / 2.0;
        let mouth_y = (left_mouth.1 + right_mouth.1) / 2.0;
        // Turned heads bring the eyes closer, never this close; upside-down ones were turned.
        (0.15..=0.75).contains(&(eyes / width))
            && nose.1 > eye_y
            && mouth_y > nose.1 - 0.02 * height
    }

    fn overlap(&self, other: &Found) -> f32 {
        let w = (self.x2.min(other.x2) - self.x1.max(other.x1)).max(0.0);
        let h = (self.y2.min(other.y2) - self.y1.max(other.y1)).max(0.0);
        let inter = w * h;
        let union = self.area() + other.area() - inter;
        if union <= 0.0 { 0.0 } else { inter / union }
    }
}

/// YuNet looks at squares of this size.
const TILE: u32 = 640;
/// Neighbouring tiles overlap this much, so a face on a border is whole in one of them.
const OVERLAP: u32 = 128;

/// Runs YuNet on `image` scaled so its longer side is `side` (in 640×640 tiles when bigger);
/// returns detections in `image`'s own pixels.
fn detect_once(session: &mut Session, image: &RgbImage, side: u32) -> Result<Vec<Found>> {
    let scale = (side as f32 / image.width().max(image.height()) as f32).min(1.0);
    let w = ((image.width() as f32 * scale).round() as u32).max(1);
    let h = ((image.height() as f32 * scale).round() as u32).max(1);
    let small = image::imageops::resize(image, w, h, FilterType::Triangle);
    let starts = |length: u32| -> Vec<u32> {
        if length <= TILE {
            return vec![0];
        }
        let mut at: Vec<u32> = (0..)
            .map(|n| n * (TILE - OVERLAP))
            .take_while(|x| x + TILE < length)
            .collect();
        at.push(length - TILE);
        at
    };
    let mut found = Vec::new();
    for top in starts(h) {
        for left in starts(w) {
            for face in detect_tile(session, &small, left, top)? {
                found.push(Found {
                    x1: face.x1 / scale,
                    y1: face.y1 / scale,
                    x2: face.x2 / scale,
                    y2: face.y2 / scale,
                    score: face.score,
                    landmarks: face.landmarks.map(|(x, y)| (x / scale, y / scale)),
                });
            }
        }
    }
    Ok(found)
}

/// One 640×640 square of `image` from (`left`, `top`), padded with black where the image ends;
/// detections in `image`'s pixels.
fn detect_tile(session: &mut Session, image: &RgbImage, left: u32, top: u32) -> Result<Vec<Found>> {
    let plane = (TILE * TILE) as usize;
    let mut input = vec![0f32; 3 * plane];
    for y in 0..TILE.min(image.height() - top) {
        for x in 0..TILE.min(image.width() - left) {
            let Rgb([r, g, b]) = *image.get_pixel(left + x, top + y);
            let i = (y * TILE + x) as usize;
            // BGR, 0–255, as OpenCV feeds it.
            input[i] = f32::from(b);
            input[plane + i] = f32::from(g);
            input[2 * plane + i] = f32::from(r);
        }
    }
    let tensor =
        Tensor::from_array(([1usize, 3, TILE as usize, TILE as usize], input)).map_err(err)?;
    let outputs = session.run(ort::inputs![tensor]).map_err(err)?;
    let get = |name: &str| -> Result<Vec<f32>> {
        let value = outputs
            .get(name)
            .ok_or_else(|| anyhow::anyhow!("the face model has no output {name}"))?;
        Ok(value.try_extract_tensor::<f32>().map_err(err)?.1.to_vec())
    };
    let (ox, oy) = (left as f32, top as f32);
    let mut found = Vec::new();
    for stride in [8u32, 16, 32] {
        let cls = get(&format!("cls_{stride}"))?;
        let obj = get(&format!("obj_{stride}"))?;
        let bbox = get(&format!("bbox_{stride}"))?;
        let kps = get(&format!("kps_{stride}"))?;
        let cols = TILE / stride;
        let rows = TILE / stride;
        if cls.len() < (cols * rows) as usize {
            bail!("unexpected face model output");
        }
        let s = stride as f32;
        for r in 0..rows {
            for c in 0..cols {
                let i = (r * cols + c) as usize;
                let score = (cls[i].clamp(0.0, 1.0) * obj[i].clamp(0.0, 1.0)).sqrt();
                if score < MIN_SCORE {
                    continue;
                }
                let cx = (c as f32 + bbox[i * 4]) * s;
                let cy = (r as f32 + bbox[i * 4 + 1]) * s;
                let bw = bbox[i * 4 + 2].exp() * s;
                let bh = bbox[i * 4 + 3].exp() * s;
                let mut landmarks = [(0.0, 0.0); 5];
                for (n, mark) in landmarks.iter_mut().enumerate() {
                    *mark = (
                        (kps[i * 10 + 2 * n] + c as f32) * s + ox,
                        (kps[i * 10 + 2 * n + 1] + r as f32) * s + oy,
                    );
                }
                found.push(Found {
                    x1: cx - bw / 2.0 + ox,
                    y1: cy - bh / 2.0 + oy,
                    x2: cx + bw / 2.0 + ox,
                    y2: cy + bh / 2.0 + oy,
                    score,
                    landmarks,
                });
            }
        }
    }
    Ok(found)
}

/// Keeps the best of overlapping detections.
fn suppress(mut found: Vec<Found>) -> Vec<Found> {
    found.retain(Found::plausible);
    found.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut kept: Vec<Found> = Vec::new();
    for face in found {
        if kept
            .iter()
            .all(|k| k.overlap(&face) < 0.3 && k.containment(&face) < 0.6)
        {
            kept.push(face);
        }
    }
    kept
}

/// Turns detections found in `image` rotated a quarter turn clockwise (`clockwise`) or
/// anticlockwise back into the original's pixels.
fn unrotate(found: Found, width: u32, height: u32, clockwise: bool) -> Found {
    let back = |(x, y): (f32, f32)| {
        if clockwise {
            // rotated (x', y') came from (y', H - x')
            (y, height as f32 - x)
        } else {
            (width as f32 - y, x)
        }
    };
    let a = back((found.x1, found.y1));
    let b = back((found.x2, found.y2));
    let mut landmarks = found.landmarks;
    for mark in &mut landmarks {
        *mark = back(*mark);
    }
    Found {
        x1: a.0.min(b.0),
        y1: a.1.min(b.1),
        x2: a.0.max(b.0),
        y2: a.1.max(b.1),
        score: found.score,
        landmarks,
    }
}

/// Every face in a photo (upright already), best first.
fn find(session: &mut Session, image: &RgbImage) -> Result<Vec<Found>> {
    let longest = image.width().max(image.height());
    let mut found = detect_once(session, image, 640)?;
    if longest > 900 {
        // Small faces in a group photo only show in a bigger copy.
        found.extend(detect_once(session, image, longest.min(1600))?);
    }
    if found.is_empty() {
        for clockwise in [true, false] {
            let turned = if clockwise {
                image::imageops::rotate90(image)
            } else {
                image::imageops::rotate270(image)
            };
            found.extend(
                detect_once(session, &turned, 640)?
                    .into_iter()
                    .map(|f| unrotate(f, image.width(), image.height(), clockwise)),
            );
        }
    }
    let shorter = image.width().min(image.height()) as f32;
    Ok(suppress(found)
        .into_iter()
        .filter(|f| (f.x2 - f.x1).min(f.y2 - f.y1) >= MIN_SIZE * shorter)
        .collect())
}

/// Where the five landmarks sit in SFace's 112×112 picture (ArcFace's template).
const TEMPLATE: [(f32, f32); 5] = [
    (38.2946, 51.6963),
    (73.5318, 51.5014),
    (56.0252, 71.7366),
    (41.5493, 92.3655),
    (70.7299, 92.2041),
];

/// The similarity transform (turn, scale, shift) that best moves `from` onto `to`:
/// `x' = a·x − b·y + tx`, `y' = b·x + a·y + ty`.
fn similarity(from: &[(f32, f32); 5], to: &[(f32, f32); 5]) -> (f32, f32, f32, f32) {
    let n = 5.0;
    let (mut fx, mut fy, mut tx, mut ty) = (0.0, 0.0, 0.0, 0.0);
    for i in 0..5 {
        fx += from[i].0;
        fy += from[i].1;
        tx += to[i].0;
        ty += to[i].1;
    }
    let (fx, fy, tx, ty) = (fx / n, fy / n, tx / n, ty / n);
    let (mut num_a, mut num_b, mut den) = (0.0, 0.0, 0.0);
    for i in 0..5 {
        let (x, y) = (from[i].0 - fx, from[i].1 - fy);
        let (u, v) = (to[i].0 - tx, to[i].1 - ty);
        num_a += x * u + y * v;
        num_b += x * v - y * u;
        den += x * x + y * y;
    }
    if den <= f32::EPSILON {
        return (1.0, 0.0, 0.0, 0.0);
    }
    let a = num_a / den;
    let b = num_b / den;
    (a, b, tx - (a * fx - b * fy), ty - (b * fx + a * fy))
}

/// The face cut out and turned upright, 112×112, as SFace wants it.
fn align(image: &RgbImage, landmarks: &[(f32, f32); 5]) -> RgbImage {
    let (a, b, tx, ty) = similarity(landmarks, &TEMPLATE);
    // Inverse: from the 112×112 picture back into the photo.
    let det = a * a + b * b;
    let (ia, ib) = (a / det, -b / det);
    RgbImage::from_fn(112, 112, |u, v| {
        let (u, v) = (u as f32 - tx, v as f32 - ty);
        let x = ia * u - ib * v;
        let y = ib * u + ia * v;
        sample(image, x, y)
    })
}

fn sample(image: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    let (w, h) = (image.width() as f32, image.height() as f32);
    if x < 0.0 || y < 0.0 || x > w - 1.0 || y > h - 1.0 {
        return Rgb([0, 0, 0]);
    }
    let (x0, y0) = (x.floor(), y.floor());
    let (dx, dy) = (x - x0, y - y0);
    let (x0, y0) = (x0 as u32, y0 as u32);
    let (x1, y1) = (
        (x0 + 1).min(image.width() - 1),
        (y0 + 1).min(image.height() - 1),
    );
    let p = |x, y| image.get_pixel(x, y).0;
    let mut out = [0u8; 3];
    for (c, value) in out.iter_mut().enumerate() {
        let top = f32::from(p(x0, y0)[c]) * (1.0 - dx) + f32::from(p(x1, y0)[c]) * dx;
        let bottom = f32::from(p(x0, y1)[c]) * (1.0 - dx) + f32::from(p(x1, y1)[c]) * dx;
        *value = (top * (1.0 - dy) + bottom * dy).round() as u8;
    }
    Rgb(out)
}

/// What a face looks like, as a unit vector.
fn describe(session: &mut Session, face: &RgbImage) -> Result<Vec<f32>> {
    let plane = 112 * 112;
    let mut input = vec![0f32; 3 * plane];
    for (x, y, Rgb([r, g, b])) in face.enumerate_pixels() {
        let i = (y * 112 + x) as usize;
        input[i] = f32::from(*r);
        input[plane + i] = f32::from(*g);
        input[2 * plane + i] = f32::from(*b);
    }
    let tensor = Tensor::from_array(([1usize, 3, 112, 112], input)).map_err(err)?;
    let outputs = session.run(ort::inputs![tensor]).map_err(err)?;
    let (_, values) = outputs[0].try_extract_tensor::<f32>().map_err(err)?;
    let norm = values
        .iter()
        .map(|v| v * v)
        .sum::<f32>()
        .sqrt()
        .max(f32::EPSILON);
    Ok(values.iter().map(|v| v / norm).collect())
}

/// How alike two descriptions are (1: the same picture, around 0: strangers).
pub fn similarity_of(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Every face in the photo with its description.
pub fn faces(
    finder: &mut Session,
    recogniser: &mut Session,
    image: &RgbImage,
) -> Result<Vec<Face>> {
    let (w, h) = (image.width() as f32, image.height() as f32);
    let mut out = Vec::new();
    for found in find(finder, image)? {
        let aligned = align(image, &found.landmarks);
        let embedding = describe(recogniser, &aligned)?;
        let x1 = found.x1.clamp(0.0, w);
        let y1 = found.y1.clamp(0.0, h);
        let x2 = found.x2.clamp(0.0, w);
        let y2 = found.y2.clamp(0.0, h);
        out.push(Face {
            x: x1 / w,
            y: y1 / h,
            width: (x2 - x1) / w,
            height: (y2 - y1) / h,
            score: found.score,
            landmarks: found.landmarks.map(|(x, y)| (x / w, y / h)),
            embedding,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_similarity_transform_finds_turn_scale_and_shift() {
        // Twice as big, a quarter turn, shifted.
        let from = TEMPLATE;
        let to = from.map(|(x, y)| (-2.0 * y + 10.0, 2.0 * x + 5.0));
        let (a, b, tx, ty) = similarity(&from, &to);
        assert!((a - 0.0).abs() < 1e-3 && (b - 2.0).abs() < 1e-3, "{a} {b}");
        assert!(
            (tx - 10.0).abs() < 1e-2 && (ty - 5.0).abs() < 1e-2,
            "{tx} {ty}"
        );
    }

    #[test]
    fn overlapping_detections_become_one() {
        let face = |x: f32, score| Found {
            x1: x,
            y1: 0.0,
            x2: x + 10.0,
            y2: 10.0,
            score,
            landmarks: [
                (x + 3.0, 4.0),
                (x + 7.0, 4.0),
                (x + 5.0, 6.0),
                (x + 3.5, 8.0),
                (x + 6.5, 8.0),
            ],
        };
        let kept = suppress(vec![face(0.0, 0.7), face(1.0, 0.9), face(50.0, 0.8)]);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].score, 0.9);
        // A box inside a bigger one is the same face.
        let mut big = face(100.0, 0.8);
        big.x2 = 130.0;
        big.y2 = 30.0;
        big.landmarks = [
            (109.0, 12.0),
            (121.0, 12.0),
            (115.0, 18.0),
            (110.0, 24.0),
            (120.0, 24.0),
        ];
        assert_eq!(suppress(vec![big, face(101.0, 0.9)]).len(), 1);
        // Landmarks that don't sit like a face's are no face.
        let mut odd = face(200.0, 0.95);
        odd.landmarks = [
            (201.0, 9.0),
            (209.0, 9.0),
            (205.0, 1.0),
            (203.0, 1.0),
            (207.0, 1.0),
        ];
        assert!(suppress(vec![odd]).is_empty());
    }

    #[test]
    fn turned_detections_come_back_upright() {
        // A point near the top-left of a 400×300 photo, turned clockwise, lies near the top-right
        // of the 300×400 picture: (H - y, x).
        let mark = (20.0, 30.0);
        let turned = (300.0 - mark.1, mark.0);
        let found = Found {
            x1: turned.0 - 1.0,
            y1: turned.1 - 1.0,
            x2: turned.0 + 1.0,
            y2: turned.1 + 1.0,
            score: 1.0,
            landmarks: [turned; 5],
        };
        let back = unrotate(found, 400, 300, true);
        assert!((back.landmarks[0].0 - mark.0).abs() < 1e-3);
        assert!((back.landmarks[0].1 - mark.1).abs() < 1e-3);
    }

    /// With the real models (`HALDEN_TEST_MODELS`) and photos (`HALDEN_TEST_FACES`, a folder of
    /// JPEGs): prints how many faces each has and how long it took.
    #[test]
    fn real_faces() {
        let (Some(models), Some(photos)) = (
            std::env::var_os("HALDEN_TEST_MODELS").map(std::path::PathBuf::from),
            std::env::var_os("HALDEN_TEST_FACES").map(std::path::PathBuf::from),
        ) else {
            return;
        };
        let sessions = super::super::onnx::Sessions::default();
        let finder = sessions
            .get(&models.join("yunet-sface/yunet.onnx"), 4)
            .unwrap();
        let recogniser = sessions
            .get(&models.join("yunet-sface/sface.onnx"), 4)
            .unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&photos)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "jpg"))
            .collect();
        names.sort();
        for path in names {
            let Ok(image) = image::open(&path) else {
                continue;
            };
            let image = image.to_rgb8();
            let started = std::time::Instant::now();
            let found = faces(
                &mut finder.lock().unwrap(),
                &mut recogniser.lock().unwrap(),
                &image,
            )
            .unwrap();
            println!(
                "FACES {} {} {:?}",
                path.file_name().unwrap().to_string_lossy(),
                found.len(),
                started.elapsed()
            );
            for face in &found {
                assert!((face.embedding.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-3);
            }
            // With HALDEN_TEST_FACES_OUT: the photo with red boxes, to look at, and the numbers,
            // for the iPhone's test to compare with.
            if let Some(out) = std::env::var_os("HALDEN_TEST_FACES_OUT") {
                let numbers: Vec<_> = found
                    .iter()
                    .map(|f| {
                        serde_json::json!({
                            "x": f.x, "y": f.y, "width": f.width, "height": f.height,
                            "embedding": f.embedding,
                        })
                    })
                    .collect();
                let mut name = path.file_name().unwrap().to_owned();
                name.push(".json");
                std::fs::write(
                    std::path::Path::new(&out).join(name),
                    serde_json::to_vec(&numbers).unwrap(),
                )
                .unwrap();
            }
            // With HALDEN_TEST_FACES_OUT: the photo with red boxes, to look at.
            if let Some(out) = std::env::var_os("HALDEN_TEST_FACES_OUT") {
                let mut marked = image.clone();
                let (w, h) = (image.width() as f32, image.height() as f32);
                for face in &found {
                    let (x1, y1) = ((face.x * w) as u32, (face.y * h) as u32);
                    let (x2, y2) = (
                        ((face.x + face.width) * w) as u32,
                        ((face.y + face.height) * h) as u32,
                    );
                    for t in 0..4 {
                        for x in x1..x2.min(image.width()) {
                            for y in [y1 + t, y2.saturating_sub(t)] {
                                if y < image.height() {
                                    marked.put_pixel(x, y, Rgb([255, 0, 0]));
                                }
                            }
                        }
                        for y in y1..y2.min(image.height()) {
                            for x in [x1 + t, x2.saturating_sub(t)] {
                                if x < image.width() {
                                    marked.put_pixel(x, y, Rgb([255, 0, 0]));
                                }
                            }
                        }
                    }
                }
                marked
                    .save(std::path::Path::new(&out).join(path.file_name().unwrap()))
                    .unwrap();
            }
        }
    }
}
