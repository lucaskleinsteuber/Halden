//! What the server keeps about how a photo looks, to find copies of it and to pick the best of
//! a series: where the picture is (borders cut off; in a screenshot, the photo shown in it), two
//! 64-bit fingerprints of it, how sharp it is (overall and in a 16 × 16 grid, for faces) and how
//! much of it is burnt out or black. Worked out from the working picture (the 2048-pixel
//! preview), never from the file's metadata.

use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, GrayImage, RgbImage};

use super::points::{self, Point};

/// Changes when what is worked out changes: photos looked at with an older version are looked
/// at again.
pub const VERSION: i64 = 2;

/// Cells of the sharpness grid along each side.
pub const GRID: usize = 16;

/// A part of a picture. In pixels while working; stored as fractions of the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub fn whole(width: u32, height: u32) -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            width: f64::from(width),
            height: f64::from(height),
        }
    }

    pub fn scaled(self, sx: f64, sy: f64) -> Self {
        Self {
            x: self.x * sx,
            y: self.y * sy,
            width: self.width * sx,
            height: self.height * sy,
        }
    }

    pub fn area(self) -> f64 {
        self.width * self.height
    }
}

/// How a photo looks.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    /// The picture without plain borders, or the photo inside a screenshot; fractions.
    pub rect: Rect,
    /// `rect` is a photo found inside a screenshot.
    pub region: bool,
    /// Perceptual fingerprint (low frequencies of the 32 × 32 grey picture).
    pub phash: u64,
    /// Difference fingerprint (brighter or darker than the neighbour, 9 × 8).
    pub dhash: u64,
    /// Variance of the Laplacian at 512 pixels: higher is sharper.
    pub sharpness: f32,
    /// The same per cell of a 16 × 16 grid over the whole picture, as 16·log2(1 + variance).
    pub sharpness_grid: Vec<u8>,
    /// Share of the picture that is black or burnt out.
    /// Marked points (see `points`).
    pub points: Vec<Point>,
    pub dark: f32,
    pub bright: f32,
}

/// Grey (luma) version of a colour picture.
pub fn luma(rgb: &RgbImage) -> GrayImage {
    let mut gray = GrayImage::new(rgb.width(), rgb.height());
    for (out, pixel) in gray.pixels_mut().zip(rgb.pixels()) {
        let [r, g, b] = pixel.0;
        out.0[0] =
            ((299 * u32::from(r) + 587 * u32::from(g) + 114 * u32::from(b) + 500) / 1000) as u8;
    }
    gray
}

/// A grey picture as numbers, for comparing.
#[derive(Debug, Clone)]
pub struct Plane {
    pub width: usize,
    pub height: usize,
    pub values: Vec<f32>,
}

impl Plane {
    pub fn at(&self, x: usize, y: usize) -> f32 {
        self.values[y * self.width + x]
    }
}

/// `rect` (pixels, may be fractional) of `source`, scaled to `width` × `height` (averaging when
/// shrinking).
pub fn sample(source: &GrayImage, rect: Rect, width: usize, height: usize) -> Plane {
    let (width, height) = (width.max(1), height.max(1));
    let rect = Rect {
        x: rect.x.clamp(0.0, f64::from(source.width()) - 1.0),
        y: rect.y.clamp(0.0, f64::from(source.height()) - 1.0),
        ..rect
    };
    let rect = Rect {
        width: rect.width.clamp(0.5, f64::from(source.width()) - rect.x),
        height: rect.height.clamp(0.5, f64::from(source.height()) - rect.y),
        ..rect
    };
    let src = DynamicImage::ImageLuma8(source.clone());
    let mut dst = DynamicImage::new_luma8(width as u32, height as u32);
    // One filter for every size: two pictures shrunk by different amounts must not differ by
    // how the filter folds fine detail back in.
    let filter = FilterType::CatmullRom;
    let resized = Resizer::new().resize(
        &src,
        &mut dst,
        &ResizeOptions::new()
            .crop(rect.x, rect.y, rect.width, rect.height)
            .resize_alg(ResizeAlg::Convolution(filter)),
    );
    let values = match resized {
        Ok(()) => dst
            .to_luma8()
            .into_raw()
            .into_iter()
            .map(f32::from)
            .collect(),
        Err(_) => vec![0.0; width * height],
    };
    Plane {
        width,
        height,
        values,
    }
}

/// Like `sample`, but without copying the source for every call: for the many small samples of
/// one comparison.
pub struct Sampler {
    source: DynamicImage,
    resizer: Resizer,
}

impl Sampler {
    pub fn new(source: &GrayImage) -> Self {
        Self {
            source: DynamicImage::ImageLuma8(source.clone()),
            resizer: Resizer::new(),
        }
    }

    pub fn width(&self) -> f64 {
        f64::from(self.source.width())
    }

    pub fn height(&self) -> f64 {
        f64::from(self.source.height())
    }

    pub fn sample(&mut self, rect: Rect, width: usize, height: usize) -> Plane {
        let (width, height) = (width.max(1), height.max(1));
        let (sw, sh) = (self.width(), self.height());
        let x = rect.x.clamp(0.0, sw - 0.5);
        let y = rect.y.clamp(0.0, sh - 0.5);
        let w = rect.width.clamp(0.25, sw - x);
        let h = rect.height.clamp(0.25, sh - y);
        let mut dst = DynamicImage::new_luma8(width as u32, height as u32);
        let filter = FilterType::CatmullRom;
        let resized = self.resizer.resize(
            &self.source,
            &mut dst,
            &ResizeOptions::new()
                .crop(x, y, w, h)
                .resize_alg(ResizeAlg::Convolution(filter)),
        );
        let values = match resized {
            Ok(()) => dst
                .to_luma8()
                .into_raw()
                .into_iter()
                .map(f32::from)
                .collect(),
            Err(_) => vec![0.0; width * height],
        };
        Plane {
            width,
            height,
            values,
        }
    }
}

/// Scales `rgb` so its longest side is at most `side`.
fn smaller(rgb: &RgbImage, side: u32) -> RgbImage {
    let (w, h) = (rgb.width().max(1), rgb.height().max(1));
    if w.max(h) <= side {
        return rgb.clone();
    }
    let scale = f64::from(side) / f64::from(w.max(h));
    let (tw, th) = (
        ((f64::from(w) * scale).round() as u32).max(1),
        ((f64::from(h) * scale).round() as u32).max(1),
    );
    let src = DynamicImage::ImageRgb8(rgb.clone());
    let mut dst = DynamicImage::new_rgb8(tw, th);
    match Resizer::new().resize(
        &src,
        &mut dst,
        &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Box)),
    ) {
        Ok(()) => dst.to_rgb8(),
        Err(_) => rgb.clone(),
    }
}

/// The picture without plain borders (bars of one colour around it, as when a photo is posted
/// as a square or shown in a screenshot), in pixels of `rgb`.
pub fn content_rect(rgb: &RgbImage) -> Rect {
    let small = smaller(rgb, 512);
    let (w, h) = (small.width() as usize, small.height() as usize);
    let (mut top, mut bottom, mut left, mut right) = (0usize, h, 0usize, w);
    // Each side in turn, so a corner belongs to whichever bar reaches it first.
    let pixel = |x: usize, y: usize| small.get_pixel(x as u32, y as u32).0;
    let plain = |pixels: &mut dyn Iterator<Item = [u8; 3]>, colour: [u8; 3]| {
        let (mut near, mut all) = (0usize, 0usize);
        for p in pixels {
            all += 1;
            if p.iter().zip(colour).all(|(a, b)| a.abs_diff(b) <= 10) {
                near += 1;
            }
        }
        all > 0 && near * 100 >= all * 98
    };
    let median = |pixels: Vec<[u8; 3]>| {
        let mut out = [0u8; 3];
        for (c, value) in out.iter_mut().enumerate() {
            let mut channel: Vec<u8> = pixels.iter().map(|p| p[c]).collect();
            channel.sort_unstable();
            *value = channel[channel.len() / 2];
        }
        out
    };
    let max_cut_h = h * 45 / 100;
    let max_cut_w = w * 45 / 100;
    // Top and bottom.
    let row = |y: usize, l: usize, r: usize| (l..r).map(move |x| pixel(x, y));
    let colour = median(row(0, 0, w).collect());
    while top < max_cut_h && plain(&mut row(top, 0, w), colour) {
        top += 1;
    }
    let colour = median(row(h - 1, 0, w).collect());
    while h - bottom < max_cut_h && bottom > top + 1 && plain(&mut row(bottom - 1, 0, w), colour) {
        bottom -= 1;
    }
    // Left and right, within what is left.
    let column = |x: usize, t: usize, b: usize| (t..b).map(move |y| pixel(x, y));
    let colour = median(column(0, top, bottom).collect());
    while left < max_cut_w && plain(&mut column(left, top, bottom), colour) {
        left += 1;
    }
    let colour = median(column(w - 1, top, bottom).collect());
    while w - right < max_cut_w
        && right > left + 1
        && plain(&mut column(right - 1, top, bottom), colour)
    {
        right -= 1;
    }
    let (sx, sy) = (
        f64::from(rgb.width()) / w as f64,
        f64::from(rgb.height()) / h as f64,
    );
    Rect {
        x: left as f64,
        y: top as f64,
        width: (right - left) as f64,
        height: (bottom - top) as f64,
    }
    .scaled(sx, sy)
}

/// The photo shown in a screenshot: the biggest band of rows that look like a photo (many
/// shades, not one colour with a few marks like text and icons), and within it the columns
/// that do. `None` when there is none big enough. Pixels of `rgb`.
pub fn photo_in_screenshot(rgb: &RgbImage) -> Option<Rect> {
    const WIDTH: u32 = 360;
    const BLOCK: usize = 12;
    let outer = content_rect(rgb);
    let scale = f64::from(WIDTH) / outer.width;
    let height = ((outer.height * scale).round() as usize).max(BLOCK);
    let gray = luma(rgb);
    let plane = sample(&gray, outer, WIDTH as usize, height);
    let (cols, rows) = (WIDTH as usize / BLOCK, height / BLOCK);
    if rows < 4 {
        return None;
    }
    // Per block: does it look like a photo? The app around it is either plain (one colour,
    // exactly) or one colour with strong marks on it (text, icons); a photo is neither, even
    // where it is soft (a sky).
    // The screen's own background: its most common shade. Text and icons sit on it; a
    // block whose most common shade it is belongs to the app, however busy its marks.
    let background = {
        let mut histogram = [0u32; 256];
        for v in &plane.values {
            histogram[(v.round() as usize).min(255)] += 1;
        }
        (0..256).max_by_key(|&i| histogram[i]).unwrap_or(0)
    };
    let mut photo = vec![false; cols * rows];
    for by in 0..rows {
        for bx in 0..cols {
            let mut histogram = [0u16; 256];
            let (mut sum, mut squares) = (0.0f32, 0.0f32);
            for y in by * BLOCK..(by + 1) * BLOCK {
                for x in bx * BLOCK..(bx + 1) * BLOCK {
                    let v = plane.at(x, y);
                    sum += v;
                    squares += v * v;
                    histogram[(v.round() as usize).min(255)] += 1;
                }
            }
            let n = (BLOCK * BLOCK) as u32;
            let mean = sum / n as f32;
            let deviation = (squares / n as f32 - mean * mean).max(0.0).sqrt();
            let mode: usize = (0..256).max_by_key(|&i| histogram[i]).unwrap_or(0);
            let count = |keep: &dyn Fn(usize) -> bool| -> u32 {
                (0..256)
                    .filter(|&i| keep(i))
                    .map(|i| u32::from(histogram[i]))
                    .sum()
            };
            let at_mode = count(&|i| i.abs_diff(mode) <= 1);
            let rest = count(&|i| i.abs_diff(mode) > 2);
            let far = count(&|i| i.abs_diff(mode) > 8);
            let plain = deviation < 1.5;
            // One shade with marks or a second shade well apart (text, icons, a card's edge);
            // a soft photo has its other shades right next to the first.
            let marked = at_mode * 5 >= n * 2 && rest * 25 >= n * 2 && far * 10 >= rest * 7;
            let on_background = mode.abs_diff(background) <= 2 && at_mode * 4 >= n;
            photo[by * cols + bx] = !plain && !marked && !on_background;
        }
    }
    // Rows that are mostly photo, joined across short gaps (a plain sky in the photo).
    let row_is_photo: Vec<bool> = (0..rows)
        .map(|by| (0..cols).filter(|&bx| photo[by * cols + bx]).count() * 100 >= cols * 50)
        .collect();
    let band = longest_run(&row_is_photo, 3)?;
    if band.1 - band.0 < 3 {
        return None;
    }
    let col_is_photo: Vec<bool> = (0..cols)
        .map(|bx| {
            (band.0..band.1).filter(|&by| photo[by * cols + bx]).count() * 100
                >= (band.1 - band.0) * 40
        })
        .collect();
    let span = longest_run(&col_is_photo, 2)?;
    let share = ((span.1 - span.0) * (band.1 - band.0)) as f64 / (cols * rows) as f64;
    // At least a sixth of the screen, and not the whole of it (then it is just a picture).
    if !(0.16..0.9).contains(&share) {
        return None;
    }
    // The blocks at the photo's edges are part photo, part app: one block more on each side,
    // then the plain bars are cut off again.
    let (x0, x1) = (span.0.saturating_sub(1), (span.1 + 1).min(cols));
    let (y0, y1) = (band.0.saturating_sub(1), (band.1 + 1).min(rows));
    let found = Rect {
        x: (x0 * BLOCK) as f64,
        y: (y0 * BLOCK) as f64,
        width: ((x1 - x0) * BLOCK) as f64,
        height: ((y1 - y0) * BLOCK) as f64,
    };
    let found = Rect {
        x: outer.x + found.x / scale,
        y: outer.y + found.y / scale,
        width: found.width / scale,
        height: found.height / scale,
    };
    // Plain bars left inside (a photo narrower than the screen).
    let crop = image::imageops::crop_imm(
        rgb,
        found.x as u32,
        found.y as u32,
        (found.width as u32).max(1),
        (found.height as u32).max(1),
    )
    .to_image();
    let inner = content_rect(&crop);
    Some(Rect {
        x: found.x + inner.x,
        y: found.y + inner.y,
        ..inner
    })
}

/// The longest run of `true` (start, end exclusive), bridging gaps of up to `gap` `false`s.
fn longest_run(flags: &[bool], gap: usize) -> Option<(usize, usize)> {
    let mut best: Option<(usize, usize, usize)> = None; // start, end, trues
    let mut i = 0;
    while i < flags.len() {
        if !flags[i] {
            i += 1;
            continue;
        }
        let start = i;
        let (mut end, mut trues, mut misses) = (i, 0usize, 0usize);
        let mut j = i;
        while j < flags.len() {
            if flags[j] {
                trues += 1;
                misses = 0;
                end = j + 1;
            } else {
                misses += 1;
                if misses > gap {
                    break;
                }
            }
            j += 1;
        }
        if best.is_none_or(|(_, _, t)| trues > t) {
            best = Some((start, end, trues));
        }
        i = end.max(i + 1);
    }
    best.map(|(s, e, _)| (s, e))
}

/// The 64-bit perceptual fingerprint of a 32 × 32 grey picture: which of the 8 × 8 lowest
/// frequencies (cosine transform) are above their median.
pub fn phash(small: &Plane) -> u64 {
    debug_assert_eq!((small.width, small.height), (32, 32));
    let cosines: Vec<[f32; 32]> = (0..8)
        .map(|u| {
            let mut row = [0.0f32; 32];
            for (x, value) in row.iter_mut().enumerate() {
                *value = ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 64.0).cos();
            }
            row
        })
        .collect();
    // Rows first, then columns.
    let mut rows = vec![[0.0f32; 8]; 32];
    for (y, out) in rows.iter_mut().enumerate() {
        for (u, c) in cosines.iter().enumerate() {
            out[u] = (0..32).map(|x| small.at(x, y) * c[x]).sum();
        }
    }
    let mut coefficients = [0.0f32; 64];
    for v in 0..8 {
        for u in 0..8 {
            coefficients[v * 8 + u] = (0..32).map(|y| rows[y][u] * cosines[v][y]).sum();
        }
    }
    let mut sorted: Vec<f32> = coefficients[1..].to_vec();
    sorted.sort_by(f32::total_cmp);
    let median = sorted[sorted.len() / 2];
    coefficients
        .iter()
        .enumerate()
        .skip(1)
        .fold(0u64, |bits, (i, c)| bits | (u64::from(*c > median) << i))
}

/// The 64-bit difference fingerprint of a 9 × 8 grey picture.
pub fn dhash(small: &Plane) -> u64 {
    debug_assert_eq!((small.width, small.height), (9, 8));
    let mut bits = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            bits |= u64::from(small.at(x + 1, y) > small.at(x, y)) << (y * 8 + x);
        }
    }
    bits
}

/// Bits that differ.
pub fn distance(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// The longest side of the pictures compared (the comparison itself looks at 600 pixels at most).
pub const MATCH_SIDE: u32 = 1024;

/// The grey picture that is compared, at most `MATCH_SIDE` pixels long.
pub fn matching_picture(rgb: &RgbImage) -> GrayImage {
    let gray = luma(rgb);
    let (w, h) = gray.dimensions();
    if w.max(h) <= MATCH_SIDE {
        return gray;
    }
    let scale = f64::from(MATCH_SIDE) / f64::from(w.max(h));
    let tw = ((f64::from(w) * scale).round() as u32).max(1);
    let th = ((f64::from(h) * scale).round() as u32).max(1);
    let plane = sample(&gray, Rect::whole(w, h), tw as usize, th as usize);
    let values = plane
        .values
        .iter()
        .map(|v| v.round().clamp(0.0, 255.0) as u8)
        .collect();
    GrayImage::from_raw(tw, th, values).unwrap_or(gray)
}

/// Works out how a photo looks. `screenshot`: look for a photo shown in it.
pub fn look(rgb: &RgbImage, screenshot: bool) -> Look {
    let (w, h) = (f64::from(rgb.width()), f64::from(rgb.height()));
    let found = screenshot.then(|| photo_in_screenshot(rgb)).flatten();
    let rect = found.unwrap_or_else(|| content_rect(rgb));
    let gray = luma(rgb);
    let phash = phash(&sample(&gray, rect, 32, 32));
    let dhash = dhash(&sample(&gray, rect, 9, 8));

    // Sharpness and exposure over the whole picture, at 512 pixels.
    let scale = (512.0 / w.max(h)).min(1.0);
    let (sw, sh) = (
        ((w * scale).round() as usize).max(3),
        ((h * scale).round() as usize).max(3),
    );
    let plane = sample(&gray, Rect::whole(rgb.width(), rgb.height()), sw, sh);
    let mut cells = vec![(0.0f64, 0.0f64, 0usize); GRID * GRID];
    let (mut sum, mut squares, mut n) = (0.0f64, 0.0f64, 0usize);
    for y in 1..sh - 1 {
        for x in 1..sw - 1 {
            let laplacian = f64::from(
                plane.at(x - 1, y) + plane.at(x + 1, y) + plane.at(x, y - 1) + plane.at(x, y + 1)
                    - 4.0 * plane.at(x, y),
            );
            sum += laplacian;
            squares += laplacian * laplacian;
            n += 1;
            let cell = &mut cells[(y * GRID / sh) * GRID + x * GRID / sw];
            cell.0 += laplacian;
            cell.1 += laplacian * laplacian;
            cell.2 += 1;
        }
    }
    let variance = |sum: f64, squares: f64, n: usize| {
        if n == 0 {
            0.0
        } else {
            (squares / n as f64 - (sum / n as f64).powi(2)).max(0.0)
        }
    };
    let sharpness = variance(sum, squares, n) as f32;
    let sharpness_grid = cells
        .iter()
        .map(|&(s, q, n)| {
            ((1.0 + variance(s, q, n)).log2() * 16.0)
                .round()
                .clamp(0.0, 255.0) as u8
        })
        .collect();
    let total = plane.values.len().max(1) as f32;
    let dark = plane.values.iter().filter(|v| **v <= 8.0).count() as f32 / total;
    let bright = plane.values.iter().filter(|v| **v >= 247.0).count() as f32 / total;
    Look {
        points: points::find(&matching_picture(rgb)),
        rect: rect.scaled(1.0 / w, 1.0 / h),
        region: found.is_some(),
        phash,
        dhash,
        sharpness,
        sharpness_grid,
        dark,
        bright,
    }
}

/// How sharp the part `rect` (fractions) of a photo is, from its grid: the sharpest cell it
/// covers (a face is sharp where its eyes are).
pub fn sharpness_in(grid: &[u8], rect: Rect) -> f32 {
    if grid.len() != GRID * GRID {
        return 0.0;
    }
    let cell = |v: f64| ((v * GRID as f64).floor().max(0.0) as usize).min(GRID - 1);
    let (x0, x1) = (cell(rect.x), cell(rect.x + rect.width));
    let (y0, y1) = (cell(rect.y), cell(rect.y + rect.height));
    let mut best = 0u8;
    for y in y0..=y1 {
        for x in x0..=x1 {
            best = best.max(grid[y * GRID + x]);
        }
    }
    f32::from(best)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    /// A made-up photo: soft shapes and fine texture, the same for the same seed.
    pub(crate) fn photo(width: u32, height: u32, seed: u64) -> RgbImage {
        crate::library::duplicates::testing::photo(width, height, seed)
    }

    #[test]
    fn plain_borders_are_cut_off() {
        let inner = photo(400, 300, 1);
        let mut framed = RgbImage::from_pixel(400, 500, Rgb([0, 0, 0]));
        image::imageops::overlay(&mut framed, &inner, 0, 100);
        let rect = content_rect(&framed);
        assert!((rect.y - 100.0).abs() <= 2.0, "{rect:?}");
        assert!((rect.height - 300.0).abs() <= 3.0, "{rect:?}");
        assert!(
            rect.x.abs() <= 1.0 && (rect.width - 400.0).abs() <= 1.0,
            "{rect:?}"
        );
        // Nothing to cut from a photo without borders.
        let rect = content_rect(&inner);
        assert_eq!(rect, Rect::whole(400, 300));
    }

    #[test]
    fn the_photo_in_a_screenshot_is_found() {
        let shown = photo(1000, 750, 2);
        let screen = crate::library::duplicates::testing::screenshot(&shown, 1179, 2556, false, 3);
        let found = photo_in_screenshot(&screen.image).expect("a photo in it");
        let truth = screen.photo;
        let iou = {
            let x0 = found.x.max(truth.x);
            let y0 = found.y.max(truth.y);
            let x1 = (found.x + found.width).min(truth.x + truth.width);
            let y1 = (found.y + found.height).min(truth.y + truth.height);
            let inter = (x1 - x0).max(0.0) * (y1 - y0).max(0.0);
            inter / (found.area() + truth.area() - inter)
        };
        assert!(iou > 0.9, "found {found:?}, shown at {truth:?}");
        // A screen of text and icons has none.
        let plain = crate::library::duplicates::testing::screenshot_without_photo(1179, 2556, 4);
        assert_eq!(photo_in_screenshot(&plain), None);
    }

    #[test]
    fn fingerprints_survive_copies_but_not_other_photos() {
        let original = photo(1600, 1200, 5);
        let a = look(&original, false);
        let copy =
            crate::library::duplicates::testing::messenger_copy(&original, 1024, 60, 0.03, 7);
        let b = look(&copy, false);
        assert!(
            distance(a.phash, b.phash) <= 8,
            "{}",
            distance(a.phash, b.phash)
        );
        let other = look(&photo(1600, 1200, 6), false);
        assert!(distance(a.phash, other.phash) > 16);
        assert!(distance(a.dhash, other.dhash) > 12);
    }

    #[test]
    fn sharpness_tells_blurred_from_sharp() {
        let sharp = photo(800, 600, 8);
        let blurred = image::imageops::blur(&sharp, 3.0);
        let (a, b) = (look(&sharp, false), look(&blurred, false));
        assert!(
            a.sharpness > b.sharpness * 3.0,
            "{} {}",
            a.sharpness,
            b.sharpness
        );
        let whole = Rect {
            x: 0.25,
            y: 0.25,
            width: 0.5,
            height: 0.5,
        };
        assert!(sharpness_in(&a.sharpness_grid, whole) > sharpness_in(&b.sharpness_grid, whole));
        // Burnt out.
        let white = RgbImage::from_pixel(100, 100, Rgb([255, 255, 255]));
        assert!(look(&white, false).bright > 0.99);
    }

    #[test]
    fn runs_bridge_short_gaps() {
        let f = |s: &str| s.chars().map(|c| c == '1').collect::<Vec<_>>();
        assert_eq!(longest_run(&f("0011101100"), 1), Some((2, 8)));
        assert_eq!(longest_run(&f("1100011110"), 2), Some((5, 9)));
        assert_eq!(longest_run(&f("0000"), 2), None);
    }
}
