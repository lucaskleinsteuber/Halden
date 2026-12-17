//! Whether two photos show the same picture: one may be smaller, compressed again, cut a little
//! at the edges, a little brighter or darker, or shown inside a screenshot. The second picture
//! is moved and scaled over the first until they line up best (a coarse search on tiny grey
//! pictures, then finer), and then compared where they overlap: how alike they are overall
//! (correlation), in structure (SSIM) and in fine detail (two shots of the same scene never
//! agree there; a copy does).

use image::GrayImage;

use super::{
    look::{Plane, Rect, Sampler},
    points::{self, Point, Similarity},
};

/// One of the two pictures: its grey working picture and the part to compare (pixels).
pub struct Side<'a> {
    pub gray: &'a GrayImage,
    pub rect: Rect,
    /// A screenshot: its other parts may be the app around the photo.
    pub screenshot: bool,
    /// `rect` is the photo found inside a screenshot.
    pub region: bool,
    /// The picture's marked points (may be empty).
    pub points: &'a [Point],
}

/// Where the first picture lies on the second: a point at fractions (x, y) of the first whole
/// picture is at (sx·x + tx, sy·y + ty) in fractions of the second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Map {
    pub sx: f64,
    pub sy: f64,
    pub tx: f64,
    pub ty: f64,
}

impl Map {
    pub fn apply(&self, rect: Rect) -> Rect {
        Rect {
            x: self.sx * rect.x + self.tx,
            y: self.sy * rect.y + self.ty,
            width: self.sx * rect.width,
            height: self.sy * rect.height,
        }
    }

    pub fn inverse(&self) -> Self {
        Self {
            sx: 1.0 / self.sx,
            sy: 1.0 / self.sy,
            tx: -self.tx / self.sx,
            ty: -self.ty / self.sy,
        }
    }
}

/// How alike two pictures are, once lined up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Verdict {
    pub same: bool,
    /// Correlation of the grey pictures at 256 pixels (1: identical up to brightness).
    pub ncc: f32,
    /// Structural similarity at 256 pixels.
    pub ssim: f32,
    /// How much fine detail the softer picture keeps of the other's (1: as much).
    pub sharpness: f32,
    /// Correlation of the fine detail, at most at 512 pixels.
    pub detail: f32,
    /// How far parts of the pictures sit apart once lined up as a whole (the most of 3 × 3
    /// tiles), as a share of the longer side: a copy lines up everywhere; another shot of the
    /// same scene is turned a little, things moved.
    pub drift: f32,
    /// Share of each picture's part that the other covers.
    pub overlap_a: f32,
    pub overlap_b: f32,
    pub map: Map,
    /// One picture is a part cut out of the other.
    pub cropped: bool,
}

/// The limits for "the same picture"; set with `halden dev dup-eval`.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub ncc: f32,
    pub ssim: f32,
    pub detail: f32,
    pub sharpness: f32,
    pub drift: f32,
    pub overlap: f32,
    /// Two screenshots without a photo in them (the same screen twice) must agree more.
    pub screen_ncc: f32,
    pub screen_ssim: f32,
}

/// Counted up when the comparison changes: pairs found different before are compared again.
pub const VERSION: i64 = 1;

impl Default for Limits {
    fn default() -> Self {
        Self {
            ncc: 0.9,
            ssim: 0.7,
            detail: 0.2,
            sharpness: 0.85,
            drift: 0.0012,
            overlap: 0.75,
            screen_ncc: 0.95,
            screen_ssim: 0.97,
        }
    }
}

impl Limits {
    pub fn judge(&self, a: &Side, b: &Side, v: &Verdict) -> bool {
        let plain_screens = a.screenshot && !a.region && b.screenshot && !b.region;
        // A screenshot's part may hold the app around the photo: only the photo side must be
        // covered (both, when neither is a screenshot).
        let covered = match (a.screenshot, b.screenshot) {
            (false, false) => v.overlap_a.min(v.overlap_b),
            (true, false) => v.overlap_b,
            (false, true) => v.overlap_a,
            (true, true) => v.overlap_a.max(v.overlap_b),
        };
        let (ncc, ssim) = if plain_screens {
            (self.screen_ncc, self.screen_ssim)
        } else {
            (self.ncc, self.ssim)
        };
        let usual = (covered >= self.overlap || v.cropped)
            && v.ncc >= ncc
            && v.ssim >= ssim
            && v.detail >= self.detail
            && v.sharpness >= self.sharpness
            && v.drift <= self.drift;
        // All but identical down to the fine detail: then less of the picture, a filter's
        // change of sharpness or a little more drift are no doubt. Another shot of the same
        // scene does not come this close.
        let identical = (covered >= 0.5 || v.cropped)
            && v.ncc >= 0.997
            && v.ssim >= 0.9
            && v.detail >= 0.97
            && v.sharpness >= 0.75
            && v.drift <= 0.002;
        usual || identical
    }
}

/// B's part placed on A's part: a point (bx, by) in pixels of B's part is at
/// (tx + s·bx, ty + s·by) in pixels of A's part.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Placement {
    s: f64,
    tx: f64,
    ty: f64,
}

/// Correlation of `a` and `b` where `b`, moved by (ox, oy), overlaps `a`, if it covers at least
/// `min_overlap` pixels and neither part is flat.
fn correlation_at(a: &Plane, b: &Plane, ox: i64, oy: i64, min_overlap: usize) -> Option<f32> {
    let x0 = ox.max(0) as usize;
    let y0 = oy.max(0) as usize;
    let x1 = (ox + b.width as i64).min(a.width as i64);
    let y1 = (oy + b.height as i64).min(a.height as i64);
    if x1 <= x0 as i64 || y1 <= y0 as i64 {
        return None;
    }
    let (x1, y1) = (x1 as usize, y1 as usize);
    let n = (x1 - x0) * (y1 - y0);
    if n < min_overlap {
        return None;
    }
    let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for y in y0..y1 {
        let ra = &a.values[y * a.width + x0..y * a.width + x1];
        let by = (y as i64 - oy) as usize;
        let bx0 = (x0 as i64 - ox) as usize;
        let rb = &b.values[by * b.width + bx0..by * b.width + bx0 + (x1 - x0)];
        let (mut ta, mut tb, mut taa, mut tbb, mut tab) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        for (&va, &vb) in ra.iter().zip(rb) {
            ta += va;
            tb += vb;
            taa += va * va;
            tbb += vb * vb;
            tab += va * vb;
        }
        sa += f64::from(ta);
        sb += f64::from(tb);
        saa += f64::from(taa);
        sbb += f64::from(tbb);
        sab += f64::from(tab);
    }
    pearson(n as f64, sa, sb, saa, sbb, sab)
}

fn pearson(n: f64, sa: f64, sb: f64, saa: f64, sbb: f64, sab: f64) -> Option<f32> {
    let va = saa - sa * sa / n;
    let vb = sbb - sb * sb / n;
    // Flat (a plain wall, a black frame): nothing to line up.
    if va < n * 4.0 || vb < n * 4.0 {
        return None;
    }
    Some(((sab - sa * sb / n) / (va * vb).sqrt()) as f32)
}

/// How well the fine detail of two pictures of the same size agrees everywhere: its
/// correlation in each of 3 × 3 tiles, the second lowest of the tiles that have detail. Another
/// shot of the same scene may line up in the middle, but never in every corner too (it is
/// turned a little, things moved); a copy does.
fn detail_correlation(a: &Plane, b: &Plane) -> f32 {
    let (w, h) = (a.width, a.height);
    if w < 9 || h < 9 {
        return 0.0;
    }
    let mut tiles = Vec::with_capacity(9);
    for ty in 0..3 {
        for tx in 0..3 {
            let (x0, x1) = (tx * w / 3, (tx + 1) * w / 3);
            let (y0, y1) = (ty * h / 3, (ty + 1) * h / 3);
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for y in y0..y1 {
                for x in x0..x1 {
                    let (p, q) = (f64::from(a.at(x, y)), f64::from(b.at(x, y)));
                    sa += p;
                    sb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as f64;
            let va = saa - sa * sa / n;
            let vb = sbb - sb * sb / n;
            // A plain tile (sky, a wall) says nothing either way.
            if va < n * 0.25 || vb < n * 0.25 {
                continue;
            }
            tiles.push(((sab - sa * sb / n) / (va * vb).sqrt()) as f32);
        }
    }
    tiles.sort_by(f32::total_cmp);
    match tiles.len() {
        0 => 0.0,
        1 => tiles[0],
        _ => tiles[1],
    }
}

/// How much fine detail the less detailed of two pictures keeps of the other's, at the same size
/// (1: as much). A copy keeps nearly all of it; a blurred shot of the same scene does not, and
/// must not stand in for the sharp one.
fn sharpness_ratio(a: &Plane, b: &Plane) -> f32 {
    let energy = |p: &Plane| {
        let n = p.values.len().max(1) as f64;
        let mean = p.values.iter().map(|v| f64::from(*v)).sum::<f64>() / n;
        p.values
            .iter()
            .map(|v| (f64::from(*v) - mean).powi(2))
            .sum::<f64>()
            / n
    };
    let (ea, eb) = (energy(a), energy(b));
    // Plain pictures have no detail to compare.
    if ea.max(eb) < 0.25 {
        return 1.0;
    }
    (ea.min(eb) / ea.max(eb)).sqrt() as f32
}

/// Correlation of two pictures of the same size.
pub fn correlation(a: &Plane, b: &Plane) -> f32 {
    correlation_at(a, b, 0, 0, 1).unwrap_or(0.0)
}

/// Mean structural similarity over 8 × 8 windows, every 4 pixels.
pub fn ssim(a: &Plane, b: &Plane) -> f32 {
    const C1: f64 = 6.5025;
    const C2: f64 = 58.5225;
    if a.width < 8 || a.height < 8 {
        return 0.0;
    }
    let (mut total, mut windows) = (0.0f64, 0usize);
    let mut y = 0;
    while y + 8 <= a.height {
        let mut x = 0;
        while x + 8 <= a.width {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for yy in y..y + 8 {
                for xx in x..x + 8 {
                    let va = f64::from(a.at(xx, yy));
                    let vb = f64::from(b.at(xx, yy));
                    sa += va;
                    sb += vb;
                    saa += va * va;
                    sbb += vb * vb;
                    sab += va * vb;
                }
            }
            let n = 64.0;
            let (ma, mb) = (sa / n, sb / n);
            let va = (saa / n - ma * ma).max(0.0);
            let vb = (sbb / n - mb * mb).max(0.0);
            let cov = sab / n - ma * mb;
            total += ((2.0 * ma * mb + C1) * (2.0 * cov + C2))
                / ((ma * ma + mb * mb + C1) * (va + vb + C2));
            windows += 1;
            x += 4;
        }
        y += 4;
    }
    (total / windows.max(1) as f64) as f32
}

/// How far the parts of two lined-up pictures of the same size sit apart: for each of 3 × 3
/// tiles with something in them, the shift (to a tenth of a pixel) at which they agree best;
/// the second largest, in pixels.
fn drift_of(a: &Plane, b: &Plane) -> f32 {
    const REACH: i64 = 3;
    let (w, h) = (a.width as i64, a.height as i64);
    if w < 9 * REACH || h < 9 * REACH {
        return f32::INFINITY;
    }
    let mut shifts = Vec::with_capacity(9);
    for ty in 0..3 {
        for tx in 0..3 {
            let x0 = REACH + tx * (w - 2 * REACH) / 3;
            let x1 = REACH + (tx + 1) * (w - 2 * REACH) / 3;
            let y0 = REACH + ty * (h - 2 * REACH) / 3;
            let y1 = REACH + (ty + 1) * (h - 2 * REACH) / 3;
            let score = |dx: i64, dy: i64| -> Option<f64> {
                let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let p = f64::from(a.values[(y * w + x) as usize]);
                        let q = f64::from(b.values[((y + dy) * w + x + dx) as usize]);
                        sa += p;
                        sb += q;
                        saa += p * p;
                        sbb += q * q;
                        sab += p * q;
                    }
                }
                let n = ((x1 - x0) * (y1 - y0)) as f64;
                let va = saa - sa * sa / n;
                let vb = sbb - sb * sb / n;
                (va >= n * 9.0 && vb >= n * 9.0).then(|| (sab - sa * sb / n) / (va * vb).sqrt())
            };
            let mut grid = [[f64::NEG_INFINITY; 7]; 7];
            let mut flat = false;
            for dy in -REACH..=REACH {
                for dx in -REACH..=REACH {
                    match score(dx, dy) {
                        Some(v) => grid[(dy + REACH) as usize][(dx + REACH) as usize] = v,
                        None => flat = true,
                    }
                }
            }
            if flat {
                continue;
            }
            let (mut bx, mut by) = (REACH as usize, REACH as usize);
            for (y, row) in grid.iter().enumerate() {
                for (x, v) in row.iter().enumerate() {
                    if *v > grid[by][bx] {
                        (bx, by) = (x, y);
                    }
                }
            }
            // Between pixels: the top of a parabola through the best and its neighbours.
            let refine = |l: f64, c: f64, r: f64| {
                let curve = l - 2.0 * c + r;
                if curve.abs() < 1e-9 {
                    0.0
                } else {
                    (0.5 * (l - r) / curve).clamp(-0.5, 0.5)
                }
            };
            let ox = if bx > 0 && bx < 6 {
                bx as f64 - REACH as f64 + refine(grid[by][bx - 1], grid[by][bx], grid[by][bx + 1])
            } else {
                bx as f64 - REACH as f64
            };
            let oy = if by > 0 && by < 6 {
                by as f64 - REACH as f64 + refine(grid[by - 1][bx], grid[by][bx], grid[by + 1][bx])
            } else {
                by as f64 - REACH as f64
            };
            shifts.push((ox, oy));
        }
    }
    if shifts.len() < 3 {
        return f32::INFINITY;
    }
    // Apart from each other, not from where the whole was placed: a shift they all share is
    // only the placement being a little off.
    let middle = |values: Vec<f64>| {
        let mut values = values;
        values.sort_by(f64::total_cmp);
        values[values.len() / 2]
    };
    let mx = middle(shifts.iter().map(|s| s.0).collect());
    let my = middle(shifts.iter().map(|s| s.1).collect());
    let mut apart: Vec<f32> = shifts
        .iter()
        .map(|(x, y)| (x - mx).hypot(y - my) as f32)
        .collect();
    apart.sort_by(|x, y| y.total_cmp(x));
    apart[1]
}

/// Mean of each pixel's (2r + 1)² neighbourhood (clamped at the edges), with a summed-area table.
fn box_mean(p: &Plane, r: usize) -> Vec<f32> {
    let (w, h) = (p.width, p.height);
    let mut sums = vec![0.0f64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0.0;
        for x in 0..w {
            row += f64::from(p.at(x, y));
            sums[(y + 1) * (w + 1) + x + 1] = sums[y * (w + 1) + x + 1] + row;
        }
    }
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let total = sums[y1 * (w + 1) + x1] - sums[y0 * (w + 1) + x1] - sums[y1 * (w + 1) + x0]
                + sums[y0 * (w + 1) + x0];
            out.push((total / ((x1 - x0) * (y1 - y0)) as f64) as f32);
        }
    }
    out
}

/// Detail a little coarser than the pixels: the 3 × 3 average minus the 9 × 9 one. Finer than
/// that is mostly compression and resampling, which differ between copies.
fn detail_of(p: &Plane) -> Plane {
    let fine = box_mean(p, 1);
    let coarse = box_mean(p, 4);
    Plane {
        width: p.width,
        height: p.height,
        values: fine.iter().zip(&coarse).map(|(f, c)| f - c).collect(),
    }
}

/// A picture prepared for comparing: samplers at two sizes.
struct Prepared {
    /// Shrunk so its part is about 600 pixels long: for the searches.
    small: Sampler,
    small_scale: f64,
    /// The working picture: for the fine detail.
    full: Sampler,
    rect: Rect,
}

impl Prepared {
    fn new(side: &Side) -> Self {
        let long = side.rect.width.max(side.rect.height).max(1.0);
        let scale = (600.0 / long).min(1.0);
        let (w, h) = (side.gray.width(), side.gray.height());
        let small = if scale < 1.0 {
            let tw = ((f64::from(w) * scale).round() as u32).max(1);
            let th = ((f64::from(h) * scale).round() as u32).max(1);
            let plane = super::look::sample(side.gray, Rect::whole(w, h), tw as usize, th as usize);
            let image = GrayImage::from_raw(
                tw,
                th,
                plane
                    .values
                    .iter()
                    .map(|v| v.round().clamp(0.0, 255.0) as u8)
                    .collect(),
            )
            .unwrap_or_else(|| side.gray.clone());
            Sampler::new(&image)
        } else {
            Sampler::new(side.gray)
        };
        let small_scale = small.width() / f64::from(w);
        Self {
            small,
            small_scale,
            full: Sampler::new(side.gray),
            rect: side.rect,
        }
    }

    /// Its part at `k` pixels per pixel of the part.
    fn part(&mut self, k: f64, full: bool) -> Plane {
        let w = ((self.rect.width * k).round() as usize).max(1);
        let h = ((self.rect.height * k).round() as usize).max(1);
        if full {
            self.full.sample(self.rect, w, h)
        } else {
            let s = self.small_scale;
            self.small.sample(self.rect.scaled(s, s), w, h)
        }
    }
}

/// B lined up on A at `k` pixels per pixel of A's part: A's pixels where B lies and B's pixels
/// there.
fn lined_up(
    a_part: &Plane,
    b: &mut Prepared,
    at: Placement,
    k: f64,
    full: bool,
) -> Option<(Plane, Plane)> {
    let rb = b.rect;
    let x0 = at.tx.max(0.0) * k;
    let y0 = at.ty.max(0.0) * k;
    let x1 = ((at.tx + at.s * rb.width) * k).min(a_part.width as f64);
    let y1 = ((at.ty + at.s * rb.height) * k).min(a_part.height as f64);
    let (c0, r0) = (x0.ceil() as usize, y0.ceil() as usize);
    let (c1, r1) = (x1.floor().max(0.0) as usize, y1.floor().max(0.0) as usize);
    if c1 < c0 + 8 || r1 < r0 + 8 {
        return None;
    }
    let crop = Rect {
        x: rb.x + (c0 as f64 / k - at.tx) / at.s,
        y: rb.y + (r0 as f64 / k - at.ty) / at.s,
        width: (c1 - c0) as f64 / k / at.s,
        height: (r1 - r0) as f64 / k / at.s,
    };
    let b_plane = if full {
        b.full.sample(crop, c1 - c0, r1 - r0)
    } else {
        let s = b.small_scale;
        b.small.sample(crop.scaled(s, s), c1 - c0, r1 - r0)
    };
    let mut values = Vec::with_capacity((c1 - c0) * (r1 - r0));
    for y in r0..r1 {
        values.extend_from_slice(&a_part.values[y * a_part.width + c0..y * a_part.width + c1]);
    }
    Some((
        Plane {
            width: c1 - c0,
            height: r1 - r0,
            values,
        },
        b_plane,
    ))
}

/// Compares two pictures: laid over each other by their points where those agree, else (soft
/// pictures without corners) by searching over sizes and places.
pub fn compare(a: &Side, b: &Side, limits: &Limits) -> Verdict {
    // From units of the longer sides to pixels.
    let long = |side: &Side| f64::from(side.gray.width().max(side.gray.height()));
    let (la, lb) = (long(a), long(b));
    let placed = points::align(a.points, b.points).map(|s| Similarity {
        a: s.a * la / lb,
        b: s.b * la / lb,
        tx: s.tx * la,
        ty: s.ty * la,
    });
    let aligned = placed.and_then(|at| compare_aligned(a, b, at, limits));
    // Where the points agree their placement is the one to judge; searching again would only
    // cost time, except for the photo inside a screenshot.
    match aligned {
        Some(verdict) if verdict.same || !(a.screenshot || b.screenshot) => verdict,
        _ => {
            let searched = compare_searched(a, b, limits);
            match aligned {
                Some(verdict) if !searched.same => verdict,
                _ => searched,
            }
        }
    }
}

/// Bilinear value of a plane, `None` outside it.
fn read(p: &Plane, x: f64, y: f64) -> Option<f32> {
    if x < -0.5 || y < -0.5 || x > p.width as f64 - 0.5 || y > p.height as f64 - 0.5 {
        return None;
    }
    let x = x.clamp(0.0, (p.width - 1) as f64);
    let y = y.clamp(0.0, (p.height - 1) as f64);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(p.width - 1), (y0 + 1).min(p.height - 1));
    let (tx, ty) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let top = p.at(x0, y0) * (1.0 - tx) + p.at(x1, y0) * tx;
    let bottom = p.at(x0, y1) * (1.0 - tx) + p.at(x1, y1) * tx;
    Some(top * (1.0 - ty) + bottom * ty)
}

/// The part of `rect` (pixels of the reference) that the other picture also shows: the biggest
/// rectangle around the middle of their overlap whose corners lie in both.
fn shared(rect: Rect, other: Rect, to_other: &Similarity) -> Option<Rect> {
    let back = to_other.inverse();
    let corners = |r: Rect| {
        [
            (r.x, r.y),
            (r.x + r.width, r.y),
            (r.x, r.y + r.height),
            (r.x + r.width, r.y + r.height),
        ]
    };
    let mapped = corners(other).map(|(x, y)| back.apply(x, y));
    let low = |v: [f64; 4]| v.into_iter().fold(f64::INFINITY, f64::min);
    let high = |v: [f64; 4]| v.into_iter().fold(f64::NEG_INFINITY, f64::max);
    let x0 = low(mapped.map(|p| p.0)).max(rect.x);
    let y0 = low(mapped.map(|p| p.1)).max(rect.y);
    let x1 = high(mapped.map(|p| p.0)).min(rect.x + rect.width);
    let y1 = high(mapped.map(|p| p.1)).min(rect.y + rect.height);
    if x1 - x0 < 16.0 || y1 - y0 < 16.0 {
        return None;
    }
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let mut keep = 1.0;
    while keep > 0.5 {
        let part = Rect {
            x: cx - (x1 - x0) / 2.0 * keep,
            y: cy - (y1 - y0) / 2.0 * keep,
            width: (x1 - x0) * keep,
            height: (y1 - y0) * keep,
        };
        let inside = corners(part).iter().all(|&(x, y)| {
            let (u, v) = to_other.apply(x, y);
            u >= other.x - 1.5
                && v >= other.y - 1.5
                && u <= other.x + other.width + 1.5
                && v <= other.y + other.height + 1.5
        });
        if inside {
            return Some(part);
        }
        keep -= 0.02;
    }
    None
}

/// The shared part at `k` pixels per pixel of the reference, ready to be laid over each other:
/// the reference's pixels and the other picture at the same fineness (so shrinking does not
/// alias). Both are sampled once, however often the placement is nudged.
struct Layers {
    part: Rect,
    a: Plane,
    b: Plane,
    /// `b`'s pixels per pixel of the other picture.
    sx: f64,
    sy: f64,
}

impl Layers {
    fn new(
        reference: &mut Sampler,
        other: &mut Sampler,
        part: Rect,
        to_other: &Similarity,
        k: f64,
    ) -> Self {
        let w = ((part.width * k).round() as usize).max(1);
        let h = ((part.height * k).round() as usize).max(1);
        let a = reference.sample(part, w, h);
        let shrink = (k / to_other.scale()).min(1.0);
        let (ow, oh) = (other.width(), other.height());
        let b = other.sample(
            Rect {
                x: 0.0,
                y: 0.0,
                width: ow,
                height: oh,
            },
            (ow * shrink).round() as usize,
            (oh * shrink).round() as usize,
        );
        let (sx, sy) = (b.width as f64 / ow, b.height as f64 / oh);
        Self { part, a, b, sx, sy }
    }

    /// The other's pixels (turned and scaled) over the reference's.
    fn warped(&self, to_other: &Similarity) -> Plane {
        let (w, h, part) = (self.a.width, self.a.height, self.part);
        let mut values = Vec::with_capacity(w * h);
        for y in 0..h {
            let py = part.y + (y as f64 + 0.5) * part.height / h as f64;
            for x in 0..w {
                let px = part.x + (x as f64 + 0.5) * part.width / w as f64;
                let (u, v) = to_other.apply(px, py);
                // Pixel middles: the similarity was fitted on points at pixel middles.
                let value = read(&self.b, u * self.sx - 0.5, v * self.sy - 0.5);
                values.push(value.unwrap_or_else(|| self.a.values[y * w + x]));
            }
        }
        Plane {
            width: w,
            height: h,
            values,
        }
    }
}

/// `t` with a further scaling and a small turn about `c` (a point of its input).
fn about(t: &Similarity, c: (f64, f64), scale: f64, angle: f64) -> Similarity {
    let (sin, cos) = angle.sin_cos();
    let a = (t.a * cos - t.b * sin) * scale;
    let b = (t.b * cos + t.a * sin) * scale;
    let centre = t.apply(c.0, c.1);
    Similarity {
        a,
        b,
        tx: centre.0 - (a * c.0 - b * c.1),
        ty: centre.1 - (b * c.0 + a * c.1),
    }
}

/// Compares two pictures laid over each other as their points say (`at`: B's pixels to A's).
fn compare_aligned(a: &Side, b: &Side, at: Similarity, limits: &Limits) -> Option<Verdict> {
    // The reference is the picture with the fewer pixels for the same things; the other is
    // shrunk onto it.
    let swapped = at.scale() > 1.0;
    let (reference, other, to_other) = if swapped {
        (b, a, at)
    } else {
        (a, b, at.inverse())
    };
    // A screenshot's photo may reach past the part found in it: next to a photo, its whole
    // screen is looked at.
    let part_of = |side: &Side, against: &Side| {
        if side.screenshot && !against.screenshot {
            Rect::whole(side.gray.width(), side.gray.height())
        } else {
            side.rect
        }
    };
    let (rect, other_rect) = (part_of(reference, other), part_of(other, reference));
    let part = shared(rect, other_rect, &to_other)?;
    let scale = to_other.scale();
    let cover_reference = (part.area() / rect.area().max(1.0)).min(1.0) as f32;
    let cover_other = (part.area() * scale * scale / other_rect.area().max(1.0)).min(1.0) as f32;
    let (overlap_a, overlap_b) = if swapped {
        (cover_other, cover_reference)
    } else {
        (cover_reference, cover_other)
    };
    // One lies (nearly) wholly in the other and is much less than it: a part cut out.
    let cropped = !a.screenshot
        && !b.screenshot
        && overlap_a.max(overlap_b) >= 0.93
        && overlap_a.min(overlap_b) >= 0.12
        && overlap_a.min(overlap_b) < 0.9;

    let mut r = Sampler::new(reference.gray);
    let mut o = Sampler::new(other.gray);
    let long = part.width.max(part.height);
    let soft = |p: Plane| Plane {
        values: box_mean(&p, 1),
        ..p
    };
    // Nudged by fractions of a pixel while the correlation grows: the points are only so exact.
    let k = (192.0 / long).min(1.0);
    let layers = Layers::new(&mut r, &mut o, part, &to_other, k);
    let score = |t: &Similarity| correlation(&layers.a, &layers.warped(t));
    let mut to_other = to_other;
    let mut current = score(&to_other);
    let centre = (part.x + part.width / 2.0, part.y + part.height / 2.0);
    for step in [1.0, 0.5, 0.25] {
        // A step moves the middle, or the edges by scaling or turning, by `step` pixels at `k`.
        let shift = step / k * scale;
        let part_of_one = 2.0 * step / (k * long);
        for nudge in 0..8 {
            let sign = if nudge % 2 == 0 { 1.0 } else { -1.0 };
            let tried = match nudge / 2 {
                0 => Similarity {
                    tx: to_other.tx + sign * shift,
                    ..to_other
                },
                1 => Similarity {
                    ty: to_other.ty + sign * shift,
                    ..to_other
                },
                2 => about(&to_other, centre, 1.0 + sign * part_of_one, 0.0),
                _ => about(&to_other, centre, 1.0, sign * part_of_one),
            };
            let value = score(&tried);
            if value > current {
                current = value;
                to_other = tried;
            }
        }
    }
    let layers = Layers::new(&mut r, &mut o, part, &to_other, (256.0 / long).min(1.0));
    let (x, y) = (soft(layers.a.clone()), soft(layers.warped(&to_other)));
    let (ncc, ssim_value) = (correlation(&x, &y), ssim(&x, &y));
    let layers = Layers::new(&mut r, &mut o, part, &to_other, (512.0 / long).min(0.6));
    let (x, y) = (detail_of(&layers.a), detail_of(&layers.warped(&to_other)));
    let (detail, sharpness) = (detail_correlation(&x, &y), sharpness_ratio(&x, &y));
    let k_drift = (384.0 / long).clamp((512.0 / long).min(0.6), 1.0);
    let layers = Layers::new(&mut r, &mut o, part, &to_other, k_drift);
    let drift =
        drift_of(&layers.a, &layers.warped(&to_other)) / layers.a.width.max(layers.a.height) as f32;

    // In fractions of the whole pictures, without the turn.
    let (to_b, aw, ah, bw, bh) = (
        at.inverse(),
        f64::from(a.gray.width()),
        f64::from(a.gray.height()),
        f64::from(b.gray.width()),
        f64::from(b.gray.height()),
    );
    let middle = if swapped {
        at.apply(part.x + part.width / 2.0, part.y + part.height / 2.0)
    } else {
        (part.x + part.width / 2.0, part.y + part.height / 2.0)
    };
    let there = to_b.apply(middle.0, middle.1);
    let (sx, sy) = (aw * to_b.scale() / bw, ah * to_b.scale() / bh);
    let map = Map {
        sx,
        sy,
        tx: there.0 / bw - sx * middle.0 / aw,
        ty: there.1 / bh - sy * middle.1 / ah,
    };
    let mut verdict = Verdict {
        same: false,
        ncc,
        ssim: ssim_value,
        detail,
        sharpness,
        drift,
        overlap_a,
        overlap_b,
        map,
        cropped,
    };
    verdict.same = limits.judge(a, b, &verdict);
    Some(verdict)
}

/// Compares two pictures by searching for the size and place that fit best.
fn compare_searched(a: &Side, b: &Side, limits: &Limits) -> Verdict {
    let mut pa = Prepared::new(a);
    let mut pb = Prepared::new(b);
    let (ra, rb) = (a.rect, b.rect);
    let long_a = ra.width.max(ra.height).max(1.0);
    // Pixels of A's part per pixel of B's part, if both show the same.
    let s0 = (ra.area() / rb.area().max(1.0)).sqrt();
    // A screenshot's part may be off (the app around the photo, a photo cut by the screen).
    let loose = a.screenshot || b.screenshot;
    let (lowest, highest, reach) = if loose {
        (0.6f64, 1.5f64, 0.3f64)
    } else {
        (0.75, 1.33, 0.2)
    };
    let factors: Vec<f64> = {
        let steps = if loose { 24 } else { 14 };
        (0..=steps)
            .map(|i| lowest * (highest / lowest).powf(i as f64 / steps as f64))
            .collect()
    };

    // Coarse: every scale and shift at 32 pixels.
    let search = |pa: &mut Prepared,
                  pb: &mut Prepared,
                  side: f64,
                  factors: &[f64],
                  around: Option<Placement>| {
        let k = side / long_a;
        let a_plane = pa.part(k, false);
        let mut found: Vec<(f32, Placement)> = Vec::new();
        for &f in factors {
            let m = s0 * f * k;
            let bw = ((rb.width * m).round() as usize).max(2);
            let bh = ((rb.height * m).round() as usize).max(2);
            let s = pb.small_scale;
            let b_plane = pb.small.sample(rb.scaled(s, s), bw, bh);
            let min_overlap = (a_plane.width * a_plane.height).min(bw * bh) / 2;
            let (cx, cy, rx, ry) = match around {
                Some(at) => (
                    (at.tx * k).round() as i64,
                    (at.ty * k).round() as i64,
                    2i64,
                    2i64,
                ),
                None => (
                    (a_plane.width as i64 - bw as i64) / 2,
                    (a_plane.height as i64 - bh as i64) / 2,
                    (a_plane.width as f64 * reach).ceil() as i64,
                    (a_plane.height as f64 * reach).ceil() as i64,
                ),
            };
            for oy in cy - ry..=cy + ry {
                for ox in cx - rx..=cx + rx {
                    if let Some(score) = correlation_at(&a_plane, &b_plane, ox, oy, min_overlap) {
                        found.push((
                            score,
                            Placement {
                                s: bw as f64 / rb.width / k,
                                tx: ox as f64 / k,
                                ty: oy as f64 / k,
                            },
                        ));
                    }
                }
            }
        }
        found.sort_by(|x, y| y.0.total_cmp(&x.0));
        found
    };
    let coarse = search(&mut pa, &mut pb, 32.0, &factors, None);
    // The best few, looked at again at 64 pixels around where they were.
    let mut best: Option<(f32, Placement)> = None;
    for &(_, at) in coarse.iter().take(4) {
        let f = at.s / s0;
        let near: Vec<f64> = [-1.0, -0.5, 0.0, 0.5, 1.0]
            .iter()
            .map(|step| f * (1.0 + 0.03 * step))
            .collect();
        if let Some(&(score, placed)) = search(&mut pa, &mut pb, 64.0, &near, Some(at)).first()
            && best.is_none_or(|(b, _)| score > b)
        {
            best = Some((score, placed));
        }
    }
    let Some((_, mut at)) = best else {
        return Verdict {
            same: false,
            ncc: 0.0,
            ssim: 0.0,
            detail: 0.0,
            sharpness: 0.0,
            drift: f32::INFINITY,
            overlap_a: 0.0,
            overlap_b: 0.0,
            map: Map {
                sx: 1.0,
                sy: 1.0,
                tx: 0.0,
                ty: 0.0,
            },
            cropped: false,
        };
    };

    // A screenshot's photo may reach past the part found in it: from here on its whole screen
    // is compared (at the scale its part set).
    let (ra_found, rb_found) = (ra, rb);
    let (mut ra, mut rb) = (ra, rb);
    if a.screenshot {
        let whole = Rect::whole(a.gray.width(), a.gray.height());
        at.tx += ra.x - whole.x;
        at.ty += ra.y - whole.y;
        ra = whole;
        pa.rect = whole;
    }
    if b.screenshot {
        let whole = Rect::whole(b.gray.width(), b.gray.height());
        at.tx -= at.s * (rb.x - whole.x);
        at.ty -= at.s * (rb.y - whole.y);
        rb = whole;
        pb.rect = whole;
    }

    // Fine: nudge the shift and scale while the correlation at 256 pixels grows.
    let k = 256.0 / long_a;
    let a256 = pa.part(k, false);
    // Compared a little soft: the finest detail is for the tests below.
    let soft = |p: Plane| Plane {
        values: box_mean(&p, 1),
        ..p
    };
    let score = |pb: &mut Prepared, at: Placement| {
        lined_up(&a256, pb, at, k, false).map_or(-1.0, |(x, y)| correlation(&soft(x), &soft(y)))
    };
    let mut current = score(&mut pb, at);
    for step in [2.0, 1.0, 0.5, 0.25] {
        let shift = step / k;
        let grow = 0.01 * step / 2.0;
        for _ in 0..3 {
            let mut moved = false;
            for candidate in [
                Placement {
                    tx: at.tx + shift,
                    ..at
                },
                Placement {
                    tx: at.tx - shift,
                    ..at
                },
                Placement {
                    ty: at.ty + shift,
                    ..at
                },
                Placement {
                    ty: at.ty - shift,
                    ..at
                },
                Placement {
                    s: at.s * (1.0 + grow),
                    ..at
                },
                Placement {
                    s: at.s / (1.0 + grow),
                    ..at
                },
            ] {
                let tried = score(&mut pb, candidate);
                if tried > current {
                    current = tried;
                    at = candidate;
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
    }
    let (ncc, ssim_value) = match lined_up(&a256, &mut pb, at, k, false) {
        Some((x, y)) => {
            let (x, y) = (soft(x), soft(y));
            (correlation(&x, &y), ssim(&x, &y))
        }
        None => (0.0, 0.0),
    };
    // Fine detail, from the working pictures: at most 512 pixels, and only as fine as both
    // pictures really are (a small copy has no detail finer than its own pixels).
    let k_detail = (512.0 / long_a).min(0.6 * (1.0f64).min(1.0 / at.s));
    let a_detail = pa.part(k_detail, true);
    let (detail, sharpness) =
        lined_up(&a_detail, &mut pb, at, k_detail, true).map_or((0.0, 0.0), |(x, y)| {
            let (x, y) = (detail_of(&x), detail_of(&y));
            (detail_correlation(&x, &y), sharpness_ratio(&x, &y))
        });
    // Drift is measured a little finer: a fraction of a pixel at 384 pixels is enough.
    let k_drift = (384.0 / long_a).min(1.0).max(k_detail);
    let a_drift = pa.part(k_drift, true);
    let drift = lined_up(&a_drift, &mut pb, at, k_drift, true).map_or(f32::INFINITY, |(x, y)| {
        drift_of(&x, &y) / x.width.max(x.height) as f32
    });

    // How much of each part the other covers. Next to a photo, a screenshot's whole screen
    // counts (the photo may reach past the part found); two screenshots, their photos.
    let (cover_a, cover_b) = match (a.screenshot, b.screenshot) {
        (true, true) => (ra_found, rb_found),
        _ => (ra, rb),
    };
    // B's pixel q (absolute) lies at A's pixel ra.x + tx + s·(q − rb.x).
    let mapped = Rect {
        x: ra.x + at.tx + at.s * (cover_b.x - rb.x),
        y: ra.y + at.ty + at.s * (cover_b.y - rb.y),
        width: at.s * cover_b.width,
        height: at.s * cover_b.height,
    };
    let ox = (mapped.x + mapped.width).min(cover_a.x + cover_a.width) - mapped.x.max(cover_a.x);
    let oy = (mapped.y + mapped.height).min(cover_a.y + cover_a.height) - mapped.y.max(cover_a.y);
    let overlap = ox.max(0.0) * oy.max(0.0);
    let overlap_a = (overlap / cover_a.area().max(1.0)) as f32;
    let overlap_b = (overlap / (at.s * at.s) / cover_b.area().max(1.0)) as f32;

    // In fractions of the whole pictures: A's pixel u lies at B's pixel rb.x + (u - ra.x - tx)/s.
    let (aw, ah) = (f64::from(a.gray.width()), f64::from(a.gray.height()));
    let (bw, bh) = (f64::from(b.gray.width()), f64::from(b.gray.height()));
    let map = Map {
        sx: aw / at.s / bw,
        sy: ah / at.s / bh,
        tx: (rb.x - (ra.x + at.tx) / at.s) / bw,
        ty: (rb.y - (ra.y + at.ty) / at.s) / bh,
    };
    let mut verdict = Verdict {
        same: false,
        ncc,
        ssim: ssim_value,
        detail,
        sharpness,
        drift,
        overlap_a,
        overlap_b,
        map,
        cropped: false,
    };
    verdict.same = limits.judge(a, b, &verdict);
    verdict
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::duplicates::{look, testing};

    fn side<'a>(gray: &'a GrayImage, screenshot: bool) -> Side<'a> {
        Side {
            gray,
            rect: Rect::whole(gray.width(), gray.height()),
            screenshot,
            region: false,
            points: &[],
        }
    }

    #[test]
    fn a_messenger_copy_is_the_same_picture() {
        let original = testing::photo(2048, 1536, 11);
        let copy = testing::messenger_copy(&original, 1280, 60, 0.04, 12);
        let (ga, gb) = (look::luma(&original), look::luma(&copy));
        let v = compare(&side(&ga, false), &side(&gb, false), &Limits::default());
        assert!(v.same, "{v:?}");
        // The map takes a point of the original to the same point of the copy (and back).
        let centre = Rect {
            x: 0.5,
            y: 0.5,
            width: 0.0,
            height: 0.0,
        };
        let there = v.map.apply(centre);
        assert!(
            (there.x - 0.5).abs() < 0.05 && (there.y - 0.5).abs() < 0.05,
            "{there:?}"
        );
        let back = v.map.inverse().apply(there);
        assert!((back.x - 0.5).abs() < 1e-9);
    }

    #[test]
    fn other_photos_and_another_shot_are_not() {
        let original = testing::photo(1600, 1200, 13);
        let ga = look::luma(&original);
        let other = look::luma(&testing::photo(1600, 1200, 14));
        let v = compare(&side(&ga, false), &side(&other, false), &Limits::default());
        assert!(!v.same, "{v:?}");
        let shot = look::luma(&testing::another_shot(&original, 15));
        let v = compare(&side(&ga, false), &side(&shot, false), &Limits::default());
        assert!(!v.same, "{v:?}");
    }

    #[test]
    fn a_screenshot_of_the_photo_is_the_same_picture() {
        let original = testing::photo(1600, 1200, 16);
        let screen = testing::screenshot(&original, 1179, 2556, true, 17);
        let found = look::photo_in_screenshot(&screen.image).expect("a photo in it");
        let (ga, gb) = (look::luma(&original), look::luma(&screen.image));
        let b = Side {
            gray: &gb,
            rect: found,
            screenshot: true,
            region: true,
            points: &[],
        };
        let v = compare(&side(&ga, false), &b, &Limits::default());
        assert!(v.same, "{v:?}");
    }

    #[test]
    fn a_part_cut_out_is_the_same_picture() {
        let original = testing::photo(1600, 1200, 18);
        let part = testing::cut_out_of(&original, 0.35, Some(1.0), 19);
        let (ga, gb) = (look::luma(&original), look::luma(&part));
        let (pa, pb) = (points::find(&ga), points::find(&gb));
        let (mut a, mut b) = (side(&ga, false), side(&gb, false));
        (a.points, b.points) = (&pa, &pb);
        let v = compare(&a, &b, &Limits::default());
        assert!(v.same && v.cropped, "{v:?}");
    }
}
