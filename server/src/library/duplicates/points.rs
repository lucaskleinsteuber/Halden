//! Marked points of a picture: corners found at several sizes, each with a short description of
//! what lies around it (the idea of ORB: FAST corners, a direction, 256 brighter-or-darker
//! tests). Points of a copy are found again in it even when only a part of the picture is left,
//! and a few matching pairs say how one picture lies on the other: size, turn and place.

use std::{collections::HashMap, sync::OnceLock};

use image::GrayImage;

use super::{
    look::{self, Rect},
    testing::Dice,
};

/// Points kept per picture.
pub const MOST: usize = 400;
/// Of these, the first ones go into the index (they are spread over the whole picture).
const INDEXED: usize = 192;
/// Sizes the picture is looked at, each smaller than the last by `STEP`.
const LEVELS: usize = 8;
const STEP: f64 = 1.26;
/// The corner test's threshold (grey levels).
const THRESHOLD: f32 = 10.0;
/// Distance of a point from the edge of its level.
const MARGIN: usize = 19;
/// Descriptions that differ in at most this many of 256 bits may be the same point.
const CLOSE: u32 = 64;
/// The same for a vote of the index, stricter: any two photos have a few alike corners.
const VOTE_CLOSE: u32 = 44;
/// Pictures whose placement the index checks, those with the most votes.
const CHECKED: usize = 200;
/// Pairs that must agree on one placement.
pub const LEAST_INLIERS: usize = 8;

/// A point: where it is (in units of the picture's longer side, so both directions measure the
/// same) and how its surroundings look.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
    pub bits: [u64; 4],
}

/// The sample positions of the 256 tests, the same for every picture.
fn pattern() -> &'static [[f32; 4]; 256] {
    static PATTERN: OnceLock<[[f32; 4]; 256]> = OnceLock::new();
    PATTERN.get_or_init(|| {
        let mut dice = Dice::new(0x0be5);
        let mut spot = move || loop {
            // Denser in the middle, within 13 pixels.
            let x = (dice.range(-13.0, 13.0) + dice.range(-13.0, 13.0)) / 2.0;
            let y = (dice.range(-13.0, 13.0) + dice.range(-13.0, 13.0)) / 2.0;
            if x * x + y * y <= 169.0 {
                break (x as f32, y as f32);
            }
        };
        std::array::from_fn(|_| {
            let (a, b) = (spot(), spot());
            [a.0, a.1, b.0, b.1]
        })
    })
}

struct Level {
    width: usize,
    values: Vec<f32>,
    /// Each pixel's 5 × 5 average, for the tests.
    soft: Vec<f32>,
}

impl Level {
    fn new(width: usize, height: usize, values: Vec<f32>) -> Self {
        let mut sums = vec![0.0f64; (width + 1) * (height + 1)];
        for y in 0..height {
            let mut row = 0.0;
            for x in 0..width {
                row += f64::from(values[y * width + x]);
                sums[(y + 1) * (width + 1) + x + 1] = sums[y * (width + 1) + x + 1] + row;
            }
        }
        let mut soft = vec![0.0f32; width * height];
        for y in 0..height {
            let (y0, y1) = (y.saturating_sub(2), (y + 3).min(height));
            for x in 0..width {
                let (x0, x1) = (x.saturating_sub(2), (x + 3).min(width));
                let w = width + 1;
                let total =
                    sums[y1 * w + x1] - sums[y0 * w + x1] - sums[y1 * w + x0] + sums[y0 * w + x0];
                soft[y * width + x] = (total / ((x1 - x0) * (y1 - y0)) as f64) as f32;
            }
        }
        Self {
            width,
            values,
            soft,
        }
    }

    fn at(&self, x: usize, y: usize) -> f32 {
        self.values[y * self.width + x]
    }

    /// FAST: nine neighbours in a row on a circle of 16 are all brighter or all darker.
    fn is_corner(&self, x: usize, y: usize) -> bool {
        const CIRCLE: [(isize, isize); 16] = [
            (0, -3),
            (1, -3),
            (2, -2),
            (3, -1),
            (3, 0),
            (3, 1),
            (2, 2),
            (1, 3),
            (0, 3),
            (-1, 3),
            (-2, 2),
            (-3, 1),
            (-3, 0),
            (-3, -1),
            (-2, -2),
            (-1, -3),
        ];
        let centre = self.at(x, y);
        let ring = |i: usize| {
            let (dx, dy) = CIRCLE[i];
            self.at(x.wrapping_add_signed(dx), y.wrapping_add_signed(dy)) - centre
        };
        // Two opposite pixels out of the four compass points must differ.
        if [0, 4, 8, 12]
            .iter()
            .filter(|&&i| ring(i).abs() > THRESHOLD)
            .count()
            < 2
        {
            return false;
        }
        let (mut up, mut down) = (0, 0);
        for i in 0..24 {
            let d = ring(i % 16);
            up = if d > THRESHOLD { up + 1 } else { 0 };
            down = if d < -THRESHOLD { down + 1 } else { 0 };
            if up >= 9 || down >= 9 {
                return true;
            }
        }
        false
    }

    /// How much of a corner it is: the weaker of the two directions the grey changes in.
    fn strength(&self, x: usize, y: usize) -> f32 {
        let (mut xx, mut yy, mut xy) = (0.0f32, 0.0f32, 0.0f32);
        for v in y - 3..=y + 3 {
            for u in x - 3..=x + 3 {
                let gx = self.at(u + 1, v) - self.at(u - 1, v);
                let gy = self.at(u, v + 1) - self.at(u, v - 1);
                xx += gx * gx;
                yy += gy * gy;
                xy += gx * gy;
            }
        }
        (xx + yy - ((xx - yy).powi(2) + 4.0 * xy * xy).sqrt()) / 2.0
    }

    fn describe(&self, x: usize, y: usize) -> [u64; 4] {
        // The direction from the point to the centre of brightness around it.
        let (mut mx, mut my) = (0.0f32, 0.0f32);
        for dy in -12isize..=12 {
            for dx in -12isize..=12 {
                if dx * dx + dy * dy <= 144 {
                    let v = self.at(x.wrapping_add_signed(dx), y.wrapping_add_signed(dy));
                    mx += dx as f32 * v;
                    my += dy as f32 * v;
                }
            }
        }
        let length = mx.hypot(my).max(1e-6);
        let (cos, sin) = (mx / length, my / length);
        let sample = |px: f32, py: f32| {
            let dx = (cos * px - sin * py).round() as isize;
            let dy = (sin * px + cos * py).round() as isize;
            self.soft[y.wrapping_add_signed(dy) * self.width + x.wrapping_add_signed(dx)]
        };
        let mut bits = [0u64; 4];
        for (i, t) in pattern().iter().enumerate() {
            if sample(t[0], t[1]) < sample(t[2], t[3]) {
                bits[i / 64] |= 1 << (i % 64);
            }
        }
        bits
    }
}

/// The marked points of a grey picture, strongest first and spread over it.
pub fn find(gray: &GrayImage) -> Vec<Point> {
    let (width, height) = (f64::from(gray.width()), f64::from(gray.height()));
    let whole = Rect::whole(gray.width(), gray.height());
    // (how good within its cell, strength, point)
    let mut all: Vec<(usize, f32, Point)> = Vec::new();
    let shares: f64 = (0..LEVELS).map(|l| STEP.powi(-2 * l as i32)).sum();
    for l in 0..LEVELS {
        let scale = STEP.powi(-(l as i32));
        let (w, h) = (
            (width * scale).round() as usize,
            (height * scale).round() as usize,
        );
        if w < 3 * MARGIN || h < 3 * MARGIN {
            break;
        }
        let values = if l == 0 {
            gray.as_raw().iter().map(|&v| f32::from(v)).collect()
        } else {
            look::sample(gray, whole, w, h).values
        };
        let level = Level::new(w, h, values);
        let mut strengths = vec![0.0f32; w * h];
        for y in MARGIN..h - MARGIN {
            for x in MARGIN..w - MARGIN {
                if level.is_corner(x, y) {
                    strengths[y * w + x] = level.strength(x, y);
                }
            }
        }
        // The strongest of each neighbourhood, sorted into 8 × 8 cells.
        let mut cells: Vec<Vec<(f32, usize, usize)>> = vec![Vec::new(); 64];
        for y in MARGIN..h - MARGIN {
            for x in MARGIN..w - MARGIN {
                let s = strengths[y * w + x];
                if s <= 0.0 {
                    continue;
                }
                let beaten = (y - 2..=y + 2).any(|v| {
                    (x - 2..=x + 2).any(|u| {
                        let other = strengths[v * w + u];
                        other > s || (other == s && (v, u) < (y, x))
                    })
                });
                if !beaten {
                    cells[(y * 8 / h) * 8 + x * 8 / w].push((s, x, y));
                }
            }
        }
        let wanted = (MOST as f64 * STEP.powi(-2 * l as i32) / shares).ceil() as usize;
        let per_cell = (wanted * 2).div_ceil(64).max(1);
        for cell in &mut cells {
            cell.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.2, a.1).cmp(&(b.2, b.1))));
            for (rank, &(s, x, y)) in cell.iter().take(per_cell).enumerate() {
                all.push((
                    rank,
                    s,
                    Point {
                        x: ((x as f64 + 0.5) / w as f64 * width / width.max(height)) as f32,
                        y: ((y as f64 + 0.5) / h as f64 * height / width.max(height)) as f32,
                        bits: level.describe(x, y),
                    },
                ));
            }
        }
    }
    all.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)));
    all.into_iter().take(MOST).map(|(_, _, p)| p).collect()
}

const BYTES: usize = 36;

/// The points as they are stored.
pub fn to_blob(points: &[Point]) -> Vec<u8> {
    let mut out = Vec::with_capacity(points.len() * BYTES);
    for p in points {
        for v in [p.x, p.y] {
            out.extend_from_slice(&((v.clamp(0.0, 1.0) * 65535.0).round() as u16).to_le_bytes());
        }
        for word in p.bits {
            out.extend_from_slice(&word.to_le_bytes());
        }
    }
    out
}

pub fn from_blob(blob: &[u8]) -> Vec<Point> {
    blob.as_chunks::<BYTES>()
        .0
        .iter()
        .map(|c| {
            let v = |i: usize| f32::from(u16::from_le_bytes([c[i], c[i + 1]])) / 65535.0;
            Point {
                x: v(0),
                y: v(2),
                bits: std::array::from_fn(|w| {
                    let mut word = [0u8; 8];
                    word.copy_from_slice(&c[4 + 8 * w..12 + 8 * w]);
                    u64::from_le_bytes(word)
                }),
            }
        })
        .collect()
}

fn differ(a: &[u64; 4], b: &[u64; 4]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x ^ y).count_ones()).sum()
}

/// How picture B lies on picture A: B's pixel q is at A's pixel
/// (a·qx − b·qy + tx, b·qx + a·qy + ty).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Similarity {
    pub a: f64,
    pub b: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Similarity {
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x - self.b * y + self.tx,
            self.b * x + self.a * y + self.ty,
        )
    }

    /// A's pixels per pixel of B.
    pub fn scale(&self) -> f64 {
        self.a.hypot(self.b)
    }

    pub fn inverse(&self) -> Self {
        let d = self.a * self.a + self.b * self.b;
        let (a, b) = (self.a / d, -self.b / d);
        Self {
            a,
            b,
            tx: -(a * self.tx - b * self.ty),
            ty: -(b * self.tx + a * self.ty),
        }
    }
}

type Pair = ((f64, f64), (f64, f64));

/// The placement that fits the pairs `(in A, in B)` best (least squares).
fn fit(pairs: &[Pair]) -> Option<Similarity> {
    let n = pairs.len() as f64;
    let (mut ax, mut ay, mut bx, mut by) = (0.0, 0.0, 0.0, 0.0);
    for (p, q) in pairs {
        ax += p.0;
        ay += p.1;
        bx += q.0;
        by += q.1;
    }
    let (ax, ay, bx, by) = (ax / n, ay / n, bx / n, by / n);
    let (mut dot, mut cross, mut square) = (0.0, 0.0, 0.0);
    for (p, q) in pairs {
        let (u, v) = (q.0 - bx, q.1 - by);
        let (x, y) = (p.0 - ax, p.1 - ay);
        dot += u * x + v * y;
        cross += u * y - v * x;
        square += u * u + v * v;
    }
    if square < 1e-5 {
        return None;
    }
    let (a, b) = (dot / square, cross / square);
    Some(Similarity {
        a,
        b,
        tx: ax - (a * bx - b * by),
        ty: ay - (b * bx + a * by),
    })
}

/// The placement most of the pairs agree on, if at least `LEAST_INLIERS` different spots do.
fn agree(pairs: &[Pair]) -> Option<Similarity> {
    if pairs.len() < LEAST_INLIERS {
        return None;
    }
    // Of the longer side.
    const LIMIT: f64 = 0.007;
    let inliers = |s: &Similarity| -> Vec<Pair> {
        let mut found: Vec<Pair> = Vec::new();
        for &(p, q) in pairs {
            let m = s.apply(q.0, q.1);
            // Each spot counts once on both sides, or one spot could stand for many.
            if (m.0 - p.0).hypot(m.1 - p.1) <= LIMIT
                && found.iter().all(|(o, r)| {
                    (o.0 - p.0).hypot(o.1 - p.1) > LIMIT && (r.0 - q.0).hypot(r.1 - q.1) > LIMIT
                })
            {
                found.push((p, q));
            }
        }
        found
    };
    // Guess from two pairs at a time, keep the guess most pairs agree with.
    let mut dice = Dice::new(pairs.len() as u64);
    let mut best: Vec<Pair> = Vec::new();
    let n = pairs.len() as u64;
    for _ in 0..600 {
        let (i, j) = (dice.below(n) as usize, dice.below(n) as usize);
        if i == j {
            continue;
        }
        let Some(guess) = fit(&[pairs[i], pairs[j]]) else {
            continue;
        };
        if !(0.08..=12.0).contains(&guess.scale()) {
            continue;
        }
        // Cheap look before the careful count.
        let close = pairs
            .iter()
            .filter(|(p, q)| {
                let m = guess.apply(q.0, q.1);
                (m.0 - p.0).hypot(m.1 - p.1) <= LIMIT
            })
            .count();
        if close <= best.len() {
            continue;
        }
        let agreeing = inliers(&guess);
        if agreeing.len() > best.len() {
            best = agreeing;
        }
    }
    // Fit again over all that agree, twice.
    for _ in 0..2 {
        if best.len() < LEAST_INLIERS {
            return None;
        }
        best = inliers(&fit(&best)?);
    }
    (best.len() >= LEAST_INLIERS).then(|| fit(&best)).flatten()
}

fn spot(p: &Point) -> (f64, f64) {
    (f64::from(p.x), f64::from(p.y))
}

fn apart(a: &Point, b: &Point) -> bool {
    (a.x - b.x).hypot(a.y - b.y) > 0.01
}

/// Where B lies on A, in units of each picture's longer side; `None` when too few points agree.
pub fn align(a: &[Point], b: &[Point]) -> Option<Similarity> {
    // Each point of B with its closest in A, if that is clearly the closest.
    let mut pairs: Vec<(u32, Pair)> = Vec::new();
    for q in b {
        let (mut best, mut second, mut at) = (u32::MAX, u32::MAX, None::<&Point>);
        for p in a {
            let d = differ(&p.bits, &q.bits);
            if d < best {
                // The same spot at another size is no rival.
                if at.is_some_and(|o| apart(o, p)) {
                    second = best;
                }
                best = d;
                at = Some(p);
            } else if d < second && at.is_some_and(|o| apart(o, p)) {
                second = d;
            }
        }
        if let Some(p) = at
            && best <= CLOSE
            && u64::from(best) * 100 < u64::from(second) * 90
        {
            pairs.push((best, (spot(p), spot(q))));
        }
    }
    pairs.sort_by_key(|p| p.0);
    let pairs: Vec<Pair> = pairs.into_iter().map(|p| p.1).collect();
    agree(&pairs)
}

/// Bits of a description that make up each of the index's keys.
const TABLES: usize = 8;
const KEY_BITS: usize = 16;

fn keys(bits: &[u64; 4]) -> [u16; TABLES] {
    std::array::from_fn(|table| {
        (0..KEY_BITS).fold(0u16, |key, i| {
            // Spread over all 256 bits, a different choice per table.
            let bit = (table * 97 + i * 41 + table * i * 7) % 256;
            key | (((bits[bit / 64] >> (bit % 64)) as u16 & 1) << i)
        })
    })
}

/// Finds which pictures share points with a given one, without comparing with each.
#[derive(Default)]
pub struct Index {
    ids: Vec<Option<String>>,
    numbers: HashMap<String, u32>,
    points: Vec<Vec<Point>>,
    tables: Vec<HashMap<u16, Vec<(u32, u16)>>>,
}

impl Index {
    /// Adds a picture's points (replacing what it had).
    pub fn add(&mut self, id: &str, points: &[Point]) {
        if let Some(old) = self.numbers.get(id) {
            // Its old entries stay behind and no longer count.
            self.ids[*old as usize] = None;
        }
        if self.tables.is_empty() {
            self.tables.resize_with(TABLES, HashMap::new);
        }
        let number = self.ids.len() as u32;
        self.ids.push(Some(id.to_owned()));
        self.numbers.insert(id.to_owned(), number);
        let kept: Vec<Point> = points.iter().take(INDEXED).copied().collect();
        for (i, p) in kept.iter().enumerate() {
            for (table, key) in self.tables.iter_mut().zip(keys(&p.bits)) {
                table.entry(key).or_default().push((number, i as u16));
            }
        }
        self.points.push(kept);
    }

    /// The pictures on which enough of `points` lie in one common placement, with the number of
    /// points they share. Shared points alone say little: any two photos have a few alike
    /// corners.
    pub fn near(&self, points: &[Point]) -> Vec<(String, u32)> {
        // Per picture: each query point with its closest there.
        let mut matches: HashMap<u32, Vec<Pair>> = HashMap::new();
        let mut closest: HashMap<u32, (u32, u16)> = HashMap::new();
        for q in points {
            closest.clear();
            for (table, key) in self.tables.iter().zip(keys(&q.bits)) {
                for &(number, i) in table.get(&key).into_iter().flatten() {
                    let d = differ(&self.points[number as usize][usize::from(i)].bits, &q.bits);
                    if d <= VOTE_CLOSE && closest.get(&number).is_none_or(|&(best, _)| d < best) {
                        closest.insert(number, (d, i));
                    }
                }
            }
            for (&number, &(_, i)) in &closest {
                let there = &self.points[number as usize][usize::from(i)];
                matches
                    .entry(number)
                    .or_default()
                    .push((spot(there), spot(q)));
            }
        }
        let mut voted: Vec<(u32, Vec<Pair>)> = matches
            .into_iter()
            .filter(|(number, pairs)| {
                pairs.len() >= LEAST_INLIERS && self.ids[*number as usize].is_some()
            })
            .collect();
        voted.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then(a.0.cmp(&b.0)));
        voted.truncate(CHECKED);
        let mut near: Vec<(String, u32)> = voted
            .into_iter()
            .filter_map(|(number, pairs)| {
                let id = self.ids[number as usize].clone()?;
                agree(&pairs)?;
                Some((id, pairs.len() as u32))
            })
            .collect();
        near.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        near
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::duplicates::testing;

    fn gray(seed: u64) -> GrayImage {
        look::luma(&testing::photo(1024, 768, seed))
    }

    #[test]
    fn a_part_of_a_picture_is_found_and_placed() {
        let whole = gray(21);
        let part = image::imageops::crop_imm(&whole, 300, 200, 560, 420).to_image();
        let (a, b) = (find(&whole), find(&part));
        let placed = align(&a, &b).expect("placed");
        // In units of the longer side (1024 and 560 pixels).
        assert!(
            (placed.scale() - 560.0 / 1024.0).abs() < 0.006,
            "{placed:?}"
        );
        assert!(
            (placed.tx - 300.0 / 1024.0).abs() < 0.004
                && (placed.ty - 200.0 / 1024.0).abs() < 0.004,
            "{placed:?}"
        );
        let mut index = Index::default();
        index.add("whole", &a);
        index.add("other", &find(&gray(22)));
        let near = index.near(&b);
        assert_eq!(
            near.first().map(|n| n.0.as_str()),
            Some("whole"),
            "{near:?}"
        );
        let other = find(&gray(23));
        assert!(align(&a, &other).is_none());
        assert!(index.near(&other).is_empty());
    }

    #[test]
    fn points_survive_storing() {
        let points = find(&gray(24));
        assert!(points.len() > 100);
        let back = from_blob(&to_blob(&points));
        assert_eq!(back.len(), points.len());
        assert_eq!(back[0].bits, points[0].bits);
        assert!((back[0].x - points[0].x).abs() < 1e-4);
    }
}
