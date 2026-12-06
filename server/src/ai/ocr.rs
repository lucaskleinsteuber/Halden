//! Reading text in photos with PaddleOCR's PP-OCRv5 (Apache-2.0): a small network marks where
//! lines of text are, a second one reads each line, letter by letter (Latin script: English,
//! German with its umlauts and ß, and most European languages). What PaddleOCR does around the
//! two networks in Python is here: scaling and normalising the picture, turning the network's
//! "text here" map into boxes (DB post-processing), cutting each line out straight, and turning
//! the reader's output into letters (CTC decoding).

use anyhow::{Context, Result, bail};
use image::{Rgb, RgbImage, imageops::FilterType};
use ort::{session::Session, value::Tensor};

/// A line of text found in a photo.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub text: String,
    /// How sure the reader is (0–1, the mean of its letters).
    pub score: f32,
    /// The line's corners, as fractions of the photo's width and height: top left, top right,
    /// bottom right, bottom left.
    pub corners: [(f32, f32); 4],
}

/// A pixel spot that counts as text in the detector's map.
pub const TEXT_THRESHOLD: f32 = 0.3;
/// A box is kept when the map is at least this sure on average inside it.
pub const BOX_THRESHOLD: f32 = 0.6;
/// Boxes grow by this much (the detector marks only the core of a line).
pub const UNCLIP_RATIO: f32 = 1.5;
/// Lines the reader is less sure about are dropped (PaddleOCR's `drop_score`).
pub const MIN_LINE_SCORE: f32 = 0.5;
/// At most this many lines are read in one photo (the biggest).
pub const MAX_LINES: usize = 150;
/// The reader's input height.
const LINE_HEIGHT: u32 = 48;
/// The widest line the reader is given.
const MAX_LINE_WIDTH: u32 = 3200;

fn err(error: ort::Error) -> anyhow::Error {
    anyhow::anyhow!("{error}")
}

/// The reader's letters: index 0 is CTC's "blank", then the dictionary, then a space.
#[derive(Debug, Clone)]
pub struct Dictionary {
    letters: Vec<String>,
}

impl Dictionary {
    /// Reads `character_dict` from PaddleOCR's `inference.yml` (a YAML list, one letter per
    /// line, some quoted).
    pub fn from_yaml(text: &str) -> Result<Self> {
        let mut letters = Vec::new();
        let mut inside = false;
        for line in text.lines() {
            if !inside {
                inside = line.trim() == "character_dict:";
                continue;
            }
            let Some(value) = line.strip_prefix("  - ") else {
                break;
            };
            letters.push(yaml_scalar(value)?);
        }
        if letters.is_empty() {
            bail!("no character_dict in the reader's settings");
        }
        Ok(Self { letters })
    }

    pub fn len(&self) -> usize {
        self.letters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
    }

    /// The letter for a class of the reader's output (`None` for blank). With one class more
    /// than blank plus the dictionary, the last one is a space.
    fn letter(&self, class: usize, classes: usize) -> Option<&str> {
        match class {
            0 => None,
            n if n <= self.letters.len() => Some(&self.letters[n - 1]),
            n if n == self.letters.len() + 1 && classes == self.letters.len() + 2 => Some(" "),
            _ => None,
        }
    }
}

/// One YAML scalar as PaddleOCR writes it: plain, 'single' ('' is a quote) or "double".
fn yaml_scalar(value: &str) -> Result<String> {
    let value = value.trim_end();
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        return Ok(inner.replace("''", "'"));
    }
    if value.starts_with('"') {
        return serde_json::from_str(value).with_context(|| format!("can't read {value}"));
    }
    Ok(value.to_owned())
}

/// The picture the detector gets: the longer side scaled to `long_side`, both sides rounded to
/// a multiple of 32, in BGR order, normalised as in training. Returns the values and the
/// size (width, height).
fn detector_input(image: &RgbImage, long_side: u32) -> (Vec<f32>, u32, u32) {
    let (w, h) = image.dimensions();
    let ratio = long_side as f32 / w.max(h).max(1) as f32;
    let round32 = |v: f32| ((v / 32.0).round() as u32 * 32).max(32);
    let (rw, rh) = (round32(w as f32 * ratio), round32(h as f32 * ratio));
    let resized = image::imageops::resize(image, rw, rh, FilterType::Triangle);
    // PaddleOCR normalises the BGR picture with ImageNet's RGB numbers, channel by channel.
    const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
    const STD: [f32; 3] = [0.229, 0.224, 0.225];
    let plane = (rw * rh) as usize;
    let mut data = vec![0f32; 3 * plane];
    for (i, pixel) in resized.pixels().enumerate() {
        let bgr = [pixel[2], pixel[1], pixel[0]];
        for c in 0..3 {
            data[c * plane + i] = (f32::from(bgr[c]) / 255.0 - MEAN[c]) / STD[c];
        }
    }
    (data, rw, rh)
}

/// Finds lines of text. Corners are in the photo's pixels.
pub fn detect(
    detector: &mut Session,
    image: &RgbImage,
    long_side: u32,
) -> Result<Vec<[(f32, f32); 4]>> {
    let (data, w, h) = detector_input(image, long_side);
    let input = Tensor::from_array(([1usize, 3, h as usize, w as usize], data)).map_err(err)?;
    let outputs = detector.run(ort::inputs![input]).map_err(err)?;
    let (shape, map) = outputs[0].try_extract_tensor::<f32>().map_err(err)?;
    let (mh, mw) = match **shape {
        [_, _, mh, mw] => (mh as usize, mw as usize),
        _ => bail!("the text detector answered in an unexpected shape {shape:?}"),
    };
    let boxes = boxes_from_map(map, mw, mh, TEXT_THRESHOLD, BOX_THRESHOLD, UNCLIP_RATIO);
    let (sx, sy) = (
        image.width() as f32 / mw as f32,
        image.height() as f32 / mh as f32,
    );
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    Ok(boxes
        .into_iter()
        .map(|quad| quad.map(|(x, y)| ((x * sx).clamp(0.0, iw), (y * sy).clamp(0.0, ih))))
        .collect())
}

/// Reads the lines at `boxes` (photo pixels), biggest first, at most [`MAX_LINES`]. Lines the
/// reader isn't sure about are left out. Corners come back as fractions.
pub fn read(
    reader: &mut Session,
    dictionary: &Dictionary,
    image: &RgbImage,
    mut boxes: Vec<[(f32, f32); 4]>,
) -> Result<Vec<Line>> {
    boxes.sort_by(|a, b| quad_area(b).total_cmp(&quad_area(a)));
    boxes.truncate(MAX_LINES);
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    let mut lines = Vec::new();
    for quad in boxes {
        let crop = crop_line(image, &quad);
        if crop.width() < 2 || crop.height() < 2 {
            continue;
        }
        let (data, width) = reader_input(&crop);
        let input = Tensor::from_array(([1usize, 3, LINE_HEIGHT as usize, width as usize], data))
            .map_err(err)?;
        let outputs = reader.run(ort::inputs![input]).map_err(err)?;
        let (shape, values) = outputs[0].try_extract_tensor::<f32>().map_err(err)?;
        let (steps, classes) = match **shape {
            [_, steps, classes] => (steps as usize, classes as usize),
            _ => bail!("the text reader answered in an unexpected shape {shape:?}"),
        };
        let (text, score) = ctc_decode(values, steps, classes, dictionary);
        let text = text.trim().to_owned();
        if text.is_empty() || score < MIN_LINE_SCORE {
            continue;
        }
        lines.push(Line {
            text,
            score,
            corners: quad.map(|(x, y)| (x / iw, y / ih)),
        });
    }
    // In reading order: top to bottom, then left to right on about the same height.
    lines.sort_by(|a, b| {
        let (ay, by) = (a.corners[0].1, b.corners[0].1);
        let height = (a.corners[3].1 - a.corners[0].1).abs().max(0.005);
        if (ay - by).abs() < height / 2.0 {
            a.corners[0].0.total_cmp(&b.corners[0].0)
        } else {
            ay.total_cmp(&by)
        }
    });
    Ok(lines)
}

/// The text of the lines, one per line.
pub fn text_of(lines: &[Line]) -> String {
    lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The reader's input for one line: 48 pixels high, as wide as the line needs (at least 320),
/// normalised to -1…1 in BGR order, padded on the right.
fn reader_input(line: &RgbImage) -> (Vec<f32>, u32) {
    let (w, h) = line.dimensions();
    let ratio = w as f32 / h.max(1) as f32;
    let resized_w = ((LINE_HEIGHT as f32 * ratio).ceil() as u32).clamp(1, MAX_LINE_WIDTH);
    let width = resized_w.max(320);
    let resized = image::imageops::resize(line, resized_w, LINE_HEIGHT, FilterType::Triangle);
    let plane = (width * LINE_HEIGHT) as usize;
    let mut data = vec![0f32; 3 * plane];
    for (x, y, pixel) in resized.enumerate_pixels() {
        let i = (y * width + x) as usize;
        let bgr = [pixel[2], pixel[1], pixel[0]];
        for c in 0..3 {
            data[c * plane + i] = f32::from(bgr[c]) / 127.5 - 1.0;
        }
    }
    (data, width)
}

/// Turns the reader's output (`steps` × `classes` probabilities, or raw scores) into text: the
/// likeliest class per step, repeats merged, blanks dropped. The score is the mean probability
/// of the letters kept.
pub fn ctc_decode(
    values: &[f32],
    steps: usize,
    classes: usize,
    dictionary: &Dictionary,
) -> (String, f32) {
    let probabilities = values.iter().all(|v| (0.0..=1.0001).contains(v));
    let mut text = String::new();
    let mut total = 0.0;
    let mut kept = 0usize;
    let mut previous = usize::MAX;
    for step in values.chunks_exact(classes).take(steps) {
        let (best, value) = step
            .iter()
            .copied()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.0));
        let probability = if probabilities {
            value
        } else {
            // Raw scores: a softmax for the one that won.
            let max = value;
            1.0 / step.iter().map(|v| (v - max).exp()).sum::<f32>()
        };
        if best != previous
            && let Some(letter) = dictionary.letter(best, classes)
        {
            text.push_str(letter);
            total += probability;
            kept += 1;
        }
        previous = best;
    }
    let score = if kept == 0 { 0.0 } else { total / kept as f32 };
    (text, score)
}

/// Boxes around the text in the detector's map (`w` × `h` values, 0–1): spots above
/// `threshold` that hang together, each as the smallest turned rectangle around it, kept when
/// the map is sure enough inside it, then grown by `unclip` (the network marks a line's core).
pub fn boxes_from_map(
    map: &[f32],
    w: usize,
    h: usize,
    threshold: f32,
    box_threshold: f32,
    unclip: f32,
) -> Vec<[(f32, f32); 4]> {
    let mut boxes = Vec::new();
    for spot in spots(map, w, h, threshold) {
        if spot.len() < 3 {
            continue;
        }
        let hull = convex_hull(spot);
        let (quad, short) = min_area_rect(&hull);
        if short < 3.0 {
            continue;
        }
        if mean_inside(map, w, h, &quad) < box_threshold {
            continue;
        }
        let grown = grow(&quad, unclip);
        let (quad, short) = min_area_rect(&grown);
        if short < 5.0 {
            continue;
        }
        boxes.push(quad);
    }
    boxes
}

/// Groups of touching pixels above the threshold (8 neighbours). For each group only the
/// leftmost and rightmost pixel of every row is kept: enough for its convex hull.
fn spots(map: &[f32], w: usize, h: usize, threshold: f32) -> Vec<Vec<(f32, f32)>> {
    let mut label = vec![u32::MAX; w * h];
    let mut found = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if label[start] != u32::MAX || map[start] <= threshold {
            continue;
        }
        let id = found.len() as u32;
        // Per row: (leftmost, rightmost).
        let mut rows: std::collections::BTreeMap<usize, (usize, usize)> = Default::default();
        label[start] = id;
        stack.push(start);
        while let Some(at) = stack.pop() {
            let (x, y) = (at % w, at / w);
            let row = rows.entry(y).or_insert((x, x));
            row.0 = row.0.min(x);
            row.1 = row.1.max(x);
            for dy in -1i64..=1 {
                for dx in -1i64..=1 {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                        continue;
                    }
                    let next = ny as usize * w + nx as usize;
                    if label[next] == u32::MAX && map[next] > threshold {
                        label[next] = id;
                        stack.push(next);
                    }
                }
            }
        }
        let mut points = Vec::with_capacity(rows.len() * 2);
        for (y, (left, right)) in rows {
            points.push((left as f32, y as f32));
            if right != left {
                points.push((right as f32, y as f32));
            }
        }
        found.push(points);
        if found.len() >= 1000 {
            break;
        }
    }
    found
}

fn cross(o: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

/// The convex hull, counter-clockwise (Andrew's monotone chain).
fn convex_hull(mut points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let mut hull: Vec<(f32, f32)> = Vec::with_capacity(points.len() * 2);
    for pass in 0..2 {
        let start = hull.len();
        let ordered: Box<dyn Iterator<Item = &(f32, f32)>> = if pass == 0 {
            Box::new(points.iter())
        } else {
            Box::new(points.iter().rev())
        };
        for &p in ordered {
            while hull.len() >= start + 2
                && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0
            {
                hull.pop();
            }
            hull.push(p);
        }
        hull.pop();
    }
    hull
}

/// The smallest turned rectangle around a convex hull (rotating calipers), with its corners
/// in reading order (top left, top right, bottom right, bottom left) and its shorter side.
fn min_area_rect(hull: &[(f32, f32)]) -> ([(f32, f32); 4], f32) {
    if hull.is_empty() {
        return ([(0.0, 0.0); 4], 0.0);
    }
    // Area, corners, shorter side.
    type Candidate = (f32, [(f32, f32); 4], f32);
    let mut best: Option<Candidate> = None;
    let n = hull.len();
    for i in 0..n.max(1) {
        let (a, b) = (hull[i], hull[(i + 1) % n]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length = (dx * dx + dy * dy).sqrt();
        let (ux, uy) = if length > 0.0 {
            (dx / length, dy / length)
        } else {
            (1.0, 0.0)
        };
        let (vx, vy) = (-uy, ux);
        let (mut min_u, mut max_u, mut min_v, mut max_v) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(px, py) in hull {
            let u = px * ux + py * uy;
            let v = px * vx + py * vy;
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(v);
            max_v = max_v.max(v);
        }
        let area = (max_u - min_u) * (max_v - min_v);
        if best.as_ref().is_none_or(|(a, _, _)| area < *a) {
            let corner = |u: f32, v: f32| (u * ux + v * vx, u * uy + v * vy);
            let quad = [
                corner(min_u, min_v),
                corner(max_u, min_v),
                corner(max_u, max_v),
                corner(min_u, max_v),
            ];
            best = Some((area, quad, (max_u - min_u).min(max_v - min_v)));
        }
    }
    let (_, quad, short) = best.expect("at least one edge");
    (order_corners(quad), short)
}

/// Top left, top right, bottom right, bottom left, as PaddleOCR orders a box: the two leftmost
/// corners make the left side (the higher one first), the two others the right.
fn order_corners(mut quad: [(f32, f32); 4]) -> [(f32, f32); 4] {
    quad.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (tl, bl) = if quad[0].1 <= quad[1].1 {
        (quad[0], quad[1])
    } else {
        (quad[1], quad[0])
    };
    let (tr, br) = if quad[2].1 <= quad[3].1 {
        (quad[2], quad[3])
    } else {
        (quad[3], quad[2])
    };
    [tl, tr, br, bl]
}

fn quad_area(quad: &[(f32, f32); 4]) -> f32 {
    let mut twice = 0.0;
    for i in 0..4 {
        let (a, b) = (quad[i], quad[(i + 1) % 4]);
        twice += a.0 * b.1 - b.0 * a.1;
    }
    (twice / 2.0).abs()
}

fn perimeter(quad: &[(f32, f32); 4]) -> f32 {
    (0..4)
        .map(|i| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt()
        })
        .sum()
}

/// The rectangle grown outwards on every side by area × ratio / perimeter (what PaddleOCR's
/// polygon offset does to a rectangle).
fn grow(quad: &[(f32, f32); 4], ratio: f32) -> Vec<(f32, f32)> {
    let distance = quad_area(quad) * ratio / perimeter(quad).max(1e-3);
    let (cx, cy) = (
        quad.iter().map(|p| p.0).sum::<f32>() / 4.0,
        quad.iter().map(|p| p.1).sum::<f32>() / 4.0,
    );
    // Along the rectangle's own sides: corner = centre ± (half width + d)·u ± (half height + d)·v.
    let (u, width) = unit(quad[0], quad[1]);
    let (v, height) = unit(quad[0], quad[3]);
    let (hw, hh) = (width / 2.0 + distance, height / 2.0 + distance);
    [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
        .iter()
        .map(|(su, sv)| {
            (
                cx + su * hw * u.0 + sv * hh * v.0,
                cy + su * hw * u.1 + sv * hh * v.1,
            )
        })
        .collect()
}

fn unit(a: (f32, f32), b: (f32, f32)) -> ((f32, f32), f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length = (dx * dx + dy * dy).sqrt();
    if length > 0.0 {
        ((dx / length, dy / length), length)
    } else {
        ((1.0, 0.0), 0.0)
    }
}

/// The map's mean inside a (convex) box.
fn mean_inside(map: &[f32], w: usize, h: usize, quad: &[(f32, f32); 4]) -> f32 {
    let min_x = quad
        .iter()
        .map(|p| p.0)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let max_x = (quad.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as usize).min(w - 1);
    let min_y = quad
        .iter()
        .map(|p| p.1)
        .fold(f32::MAX, f32::min)
        .floor()
        .max(0.0) as usize;
    let max_y = (quad.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as usize).min(h - 1);
    let (mut sum, mut count) = (0.0, 0usize);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p = (x as f32, y as f32);
            // Inside a convex quad in either winding: the same side of all four edges (on an
            // edge counts as inside).
            let sides: Vec<f32> = (0..4)
                .map(|i| cross(quad[i], quad[(i + 1) % 4], p))
                .collect();
            if sides.iter().all(|s| *s >= -0.5) || sides.iter().all(|s| *s <= 0.5) {
                sum += map[y * w + x];
                count += 1;
            }
        }
    }
    if count == 0 { 0.0 } else { sum / count as f32 }
}

/// Cuts a line out of the photo along its box, straightened; a box much taller than wide is
/// turned on its side (text running down).
fn crop_line(image: &RgbImage, quad: &[(f32, f32); 4]) -> RgbImage {
    let dist = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let width = dist(quad[0], quad[1])
        .max(dist(quad[3], quad[2]))
        .round()
        .max(1.0) as u32;
    let height = dist(quad[0], quad[3])
        .max(dist(quad[1], quad[2]))
        .round()
        .max(1.0) as u32;
    let (iw, ih) = (image.width() as f32, image.height() as f32);
    let mut out = RgbImage::new(width, height);
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let (u, v) = (
            (x as f32 + 0.5) / width as f32,
            (y as f32 + 0.5) / height as f32,
        );
        // Bilinear between the four corners (the box may be a little off a rectangle).
        let top = (
            quad[0].0 + (quad[1].0 - quad[0].0) * u,
            quad[0].1 + (quad[1].1 - quad[0].1) * u,
        );
        let bottom = (
            quad[3].0 + (quad[2].0 - quad[3].0) * u,
            quad[3].1 + (quad[2].1 - quad[3].1) * u,
        );
        let (sx, sy) = (
            top.0 + (bottom.0 - top.0) * v,
            top.1 + (bottom.1 - top.1) * v,
        );
        // A pixel's middle is at +0.5.
        *pixel = sample(
            image,
            (sx - 0.5).clamp(0.0, iw - 1.0),
            (sy - 0.5).clamp(0.0, ih - 1.0),
        );
    }
    if height as f32 / width as f32 >= 1.5 {
        image::imageops::rotate270(&out)
    } else {
        out
    }
}

fn sample(image: &RgbImage, x: f32, y: f32) -> Rgb<u8> {
    let (x0, y0) = (x.floor() as u32, y.floor() as u32);
    let (x1, y1) = (
        (x0 + 1).min(image.width() - 1),
        (y0 + 1).min(image.height() - 1),
    );
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut result = [0u8; 3];
    for (c, value) in result.iter_mut().enumerate() {
        let at = |x: u32, y: u32| f32::from(image.get_pixel(x, y)[c]);
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        *value = (top * (1.0 - fy) + bottom * fy).round() as u8;
    }
    Rgb(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dictionary() -> Dictionary {
        Dictionary::from_yaml(
            "PostProcess:\n  name: CTCLabelDecode\n  character_dict:\n  - '0'\n  - a\n  - b\n  - ''''\n  - ä\n  - \"\\\"\"\n",
        )
        .unwrap()
    }

    #[test]
    fn reads_the_dictionary_as_paddleocr_writes_it() {
        let dictionary = dictionary();
        assert_eq!(dictionary.letters, ["0", "a", "b", "'", "ä", "\""]);
        assert_eq!(dictionary.letter(0, 8), None, "blank");
        assert_eq!(dictionary.letter(1, 8), Some("0"));
        assert_eq!(
            dictionary.letter(7, 8),
            Some(" "),
            "the last class is a space"
        );
        assert_eq!(
            dictionary.letter(7, 7),
            None,
            "unless there is no such class"
        );
        assert!(Dictionary::from_yaml("Global:\n  x: 1\n").is_err());
    }

    fn steps(classes: usize, best: &[usize]) -> Vec<f32> {
        let mut values = Vec::new();
        for &b in best {
            let mut step = vec![0.01; classes];
            step[b] = 0.9;
            values.extend(step);
        }
        values
    }

    #[test]
    fn ctc_merges_repeats_and_drops_blanks() {
        let dictionary = dictionary();
        // a a _ a b ä ä _ space 0  →  "aabä 0"
        let values = steps(8, &[2, 2, 0, 2, 3, 5, 5, 0, 7, 1]);
        let (text, score) = ctc_decode(&values, 10, 8, &dictionary);
        assert_eq!(text, "aabä 0");
        assert!((score - 0.9).abs() < 1e-4);
        // Raw scores instead of probabilities: the same letters.
        let raw: Vec<f32> = values.iter().map(|v| v.ln() * 3.0).collect();
        assert_eq!(ctc_decode(&raw, 10, 8, &dictionary).0, "aabä 0");
        assert_eq!(
            ctc_decode(&steps(8, &[0, 0]), 2, 8, &dictionary),
            (String::new(), 0.0)
        );
    }

    /// A map with a turned bar of "text" gives one box around it, grown a little.
    #[test]
    fn finds_a_turned_line_in_the_map() {
        let (w, h) = (200usize, 120usize);
        let mut map = vec![0.0f32; w * h];
        let angle = 10f32.to_radians();
        let (cx, cy) = (100.0f32, 60.0f32);
        for y in 0..h {
            for x in 0..w {
                let (dx, dy) = (x as f32 - cx, y as f32 - cy);
                let u = dx * angle.cos() + dy * angle.sin();
                let v = -dx * angle.sin() + dy * angle.cos();
                if u.abs() <= 60.0 && v.abs() <= 8.0 {
                    map[y * w + x] = 0.95;
                }
            }
        }
        // Noise that is too small or not sure enough.
        map[5 * w + 5] = 0.9;
        for y in 100..110 {
            for x in 10..40 {
                map[y * w + x] = 0.4;
            }
        }
        let boxes = boxes_from_map(&map, w, h, TEXT_THRESHOLD, BOX_THRESHOLD, UNCLIP_RATIO);
        assert_eq!(boxes.len(), 1, "{boxes:?}");
        let quad = boxes[0];
        let (_, width) = unit(quad[0], quad[1]);
        let (_, height) = unit(quad[0], quad[3]);
        // 120 × 16 at the core; grown by area·1.5/perimeter ≈ 10.4 on every side.
        assert!((width - 140.0).abs() < 4.0, "width {width}");
        assert!((height - 36.0).abs() < 4.0, "height {height}");
        let (u, _) = unit(quad[0], quad[1]);
        assert!(
            (u.1.atan2(u.0).to_degrees() - 10.0).abs() < 2.0,
            "turned like the bar"
        );
        assert!(
            quad[0].0 < quad[1].0 && quad[0].1 < quad[3].1,
            "reading order"
        );
    }

    #[test]
    fn the_smallest_rectangle_of_a_square_turned_45_degrees_is_itself() {
        let hull = convex_hull(vec![
            (10.0, 0.0),
            (20.0, 10.0),
            (10.0, 20.0),
            (0.0, 10.0),
            (10.0, 10.0),
        ]);
        assert_eq!(hull.len(), 4, "the middle point is inside");
        let (quad, short) = min_area_rect(&hull);
        assert!((quad_area(&quad) - 200.0).abs() < 0.5);
        assert!((short - 200f32.sqrt()).abs() < 0.01);
    }

    /// A line cut out straight: a dark bar on light ground stays a bar; a tall box is turned.
    #[test]
    fn cuts_lines_out_straight() {
        let mut image = RgbImage::from_pixel(100, 60, Rgb([240, 240, 240]));
        for y in 20..30 {
            for x in 10..90 {
                image.put_pixel(x, y, Rgb([10, 10, 10]));
            }
        }
        let quad = [(10.0, 20.0), (90.0, 20.0), (90.0, 30.0), (10.0, 30.0)];
        let line = crop_line(&image, &quad);
        assert_eq!(line.dimensions(), (80, 10));
        assert!(line.pixels().all(|p| p[0] < 40));
        let tall = [(10.0, 0.0), (20.0, 0.0), (20.0, 50.0), (10.0, 50.0)];
        assert_eq!(crop_line(&image, &tall).dimensions(), (50, 10));
        let (data, width) = reader_input(&line);
        assert_eq!(width, 384, "48 high keeps the 8:1 shape");
        assert_eq!(data.len(), 3 * 48 * 384);
        assert!(data.iter().all(|v| (-1.0..=1.0).contains(v)));
    }

    /// With the real models (`HALDEN_TEST_MODELS=<folder>` with `ppocr/det.onnx`, `rec.onnx`,
    /// `rec.yml`) and rendered pictures (`HALDEN_TEST_OCR=<folder>`: straight.png, turned.png,
    /// photo.png, made by a script in Local/): the words come out right, umlauts included.
    #[test]
    fn reads_rendered_text() {
        let (Some(models), Some(pictures)) = (
            std::env::var_os("HALDEN_TEST_MODELS").map(std::path::PathBuf::from),
            std::env::var_os("HALDEN_TEST_OCR").map(std::path::PathBuf::from),
        ) else {
            return;
        };
        let sessions = crate::ai::onnx::Sessions::default();
        let detector = sessions.get(&models.join("ppocr/det.onnx"), 4).unwrap();
        let reader = sessions.get(&models.join("ppocr/rec.onnx"), 4).unwrap();
        let dictionary =
            Dictionary::from_yaml(&std::fs::read_to_string(models.join("ppocr/rec.yml")).unwrap())
                .unwrap();
        for (name, long_side, expected) in [
            (
                "straight.png",
                960,
                &[
                    "Stromrechnung Dezember",
                    "4711-0815",
                    "84,50 EUR",
                    "Grüße aus Köln",
                    "INVOICE TOTAL 123.45",
                ][..],
            ),
            (
                "turned.png",
                960,
                &["Stromrechnung", "Grüße aus Köln", "INVOICE"][..],
            ),
            (
                "photo.png",
                960,
                &["Straße der Einheit 12", "Öffnungszeiten"][..],
            ),
        ] {
            let image = image::open(pictures.join(name)).unwrap().to_rgb8();
            let started = std::time::Instant::now();
            let boxes = detect(&mut detector.lock().unwrap(), &image, long_side).unwrap();
            let lines = read(&mut reader.lock().unwrap(), &dictionary, &image, boxes).unwrap();
            let text = text_of(&lines);
            eprintln!("{name} in {:?}:\n{text}", started.elapsed());
            for want in expected {
                assert!(text.contains(want), "{name}: {want:?} missing in {text:?}");
            }
        }
    }

    #[test]
    fn the_detector_gets_multiples_of_32() {
        let image = RgbImage::from_pixel(4032, 3024, Rgb([255, 0, 0]));
        let (data, w, h) = detector_input(&image, 960);
        assert_eq!((w, h), (960, 736));
        // Blue comes first (BGR): a red picture has its highest values in the last plane.
        let plane = (w * h) as usize;
        assert!(data[0] < 0.0 && data[2 * plane] > 2.0);
    }
}
