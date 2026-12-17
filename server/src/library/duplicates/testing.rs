//! Made-up pictures for the duplicate tests and `halden dev dup-eval`: photos (soft shapes and
//! fine texture), the copies a messenger makes of them (smaller, compressed again, cut a little,
//! brighter or darker), screenshots of them inside an app, and another shot of the same scene
//! (moved, turned a little, with its own noise). The same seed always gives the same picture.

use image::{Rgb, RgbImage};

use super::look::Rect;

/// A small, fixed random number generator (SplitMix64), so pictures never change.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }

    pub fn roll(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// 0 ≤ x < 1.
    pub fn unit(&mut self) -> f64 {
        (self.roll() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.roll() % n.max(1)
    }
}

/// A smooth random field, `cell` pixels between its random points.
fn smooth_field(width: u32, height: u32, cell: f64, dice: &mut Dice) -> Vec<f32> {
    let gw = (f64::from(width) / cell).ceil() as usize + 2;
    let gh = (f64::from(height) / cell).ceil() as usize + 2;
    let grid: Vec<f32> = (0..gw * gh).map(|_| dice.unit() as f32).collect();
    let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
    let mut out = Vec::with_capacity((width * height) as usize);
    for y in 0..height {
        let fy = f64::from(y) / cell;
        let (iy, ty) = (fy.floor() as usize, smooth(fy.fract()));
        for x in 0..width {
            let fx = f64::from(x) / cell;
            let (ix, tx) = (fx.floor() as usize, smooth(fx.fract()));
            let g = |i: usize, j: usize| f64::from(grid[j * gw + i]);
            let top = g(ix, iy) * (1.0 - tx) + g(ix + 1, iy) * tx;
            let bottom = g(ix, iy + 1) * (1.0 - tx) + g(ix + 1, iy + 1) * tx;
            out.push((top * (1.0 - ty) + bottom * ty) as f32);
        }
    }
    out
}

/// A made-up photo: colours that change softly, a few soft shapes and fine texture.
pub fn photo(width: u32, height: u32, seed: u64) -> RgbImage {
    let mut dice = Dice::new(seed);
    let long = f64::from(width.max(height));
    let mut channels: Vec<Vec<f32>> = Vec::new();
    for _ in 0..3 {
        let mut sum = vec![0.0f32; (width * height) as usize];
        for (octave, amplitude) in [
            (0.5, 1.0f32),
            (0.25, 0.5),
            (0.12, 0.3),
            (0.05, 0.2),
            (0.012, 0.12),
        ] {
            let field = smooth_field(width, height, long * octave, &mut dice);
            for (s, f) in sum.iter_mut().zip(field) {
                *s += f * amplitude;
            }
        }
        channels.push(sum);
    }
    let mut image = RgbImage::new(width, height);
    for (i, pixel) in image.pixels_mut().enumerate() {
        for c in 0..3 {
            pixel.0[c] = (channels[c][i] / 2.12 * 220.0 + 18.0).clamp(0.0, 255.0) as u8;
        }
    }
    // Soft shapes.
    for _ in 0..(6 + dice.below(8)) {
        let (cx, cy) = (
            dice.range(0.0, f64::from(width)),
            dice.range(0.0, f64::from(height)),
        );
        let (rx, ry) = (dice.range(0.03, 0.25) * long, dice.range(0.03, 0.25) * long);
        let colour = [
            dice.below(256) as f64,
            dice.below(256) as f64,
            dice.below(256) as f64,
        ];
        let strength = dice.range(0.4, 0.9);
        let (x0, x1) = ((cx - rx).max(0.0) as u32, ((cx + rx) as u32).min(width));
        let (y0, y1) = ((cy - ry).max(0.0) as u32, ((cy + ry) as u32).min(height));
        for y in y0..y1 {
            for x in x0..x1 {
                let d = ((f64::from(x) - cx) / rx).powi(2) + ((f64::from(y) - cy) / ry).powi(2);
                if d < 1.0 {
                    let w = strength * (1.0 - d).min(0.15) / 0.15;
                    let p = image.get_pixel_mut(x, y);
                    for c in 0..3 {
                        p.0[c] = (f64::from(p.0[c]) * (1.0 - w) + colour[c] * w) as u8;
                    }
                }
            }
        }
    }
    // Fine texture and a little noise.
    let texture = smooth_field(width, height, 3.0, &mut dice);
    for (i, pixel) in image.pixels_mut().enumerate() {
        let t = (texture[i] - 0.5) * 24.0 + (dice.unit() as f32 - 0.5) * 6.0;
        for channel in &mut pixel.0 {
            *channel = (f32::from(*channel) + t).clamp(0.0, 255.0) as u8;
        }
    }
    image
}

fn resized(image: &RgbImage, width: u32, height: u32) -> RgbImage {
    image::imageops::resize(
        image,
        width.max(1),
        height.max(1),
        image::imageops::FilterType::Triangle,
    )
}

fn jpeg_round_trip(image: &RgbImage, quality: u8) -> RgbImage {
    let mut bytes = Vec::new();
    let encoded =
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(image);
    if encoded.is_err() {
        return image.clone();
    }
    image::load_from_memory(&bytes).map_or_else(|_| image.clone(), |d| d.to_rgb8())
}

/// What a messenger sends on: cut by up to `cut` (share of each side, split at random between
/// the edges), a little brighter or darker, `long_side` pixels long and compressed again.
pub fn messenger_copy(
    original: &RgbImage,
    long_side: u32,
    quality: u8,
    cut: f64,
    seed: u64,
) -> RgbImage {
    let mut dice = Dice::new(seed);
    let (w, h) = (f64::from(original.width()), f64::from(original.height()));
    let (cut_w, cut_h) = (dice.range(0.0, cut) * w, dice.range(0.0, cut) * h);
    let (left, top) = (dice.unit() * cut_w, dice.unit() * cut_h);
    let cropped = image::imageops::crop_imm(
        original,
        left as u32,
        top as u32,
        (w - cut_w) as u32,
        (h - cut_h) as u32,
    )
    .to_image();
    let (cw, ch) = (f64::from(cropped.width()), f64::from(cropped.height()));
    let scale = (f64::from(long_side) / cw.max(ch)).min(1.0);
    let mut small = resized(
        &cropped,
        (cw * scale).round() as u32,
        (ch * scale).round() as u32,
    );
    let brightness = dice.range(0.95, 1.05);
    for p in small.pixels_mut() {
        for channel in &mut p.0 {
            *channel = (f64::from(*channel) * brightness).clamp(0.0, 255.0) as u8;
        }
    }
    jpeg_round_trip(&small, quality)
}

/// Another shot of the same scene a moment later: moved by a few percent, turned by a degree or
/// two, the scene shifted a little here and there, with its own noise and exposure.
pub fn another_shot(original: &RgbImage, seed: u64) -> RgbImage {
    let mut dice = Dice::new(seed);
    let (w, h) = (original.width(), original.height());
    let (fw, fh) = (f64::from(w), f64::from(h));
    let angle = dice.range(1.0, 2.5).to_radians() * if dice.unit() < 0.5 { -1.0 } else { 1.0 };
    let (shift_x, shift_y) = (dice.range(-0.06, 0.06) * fw, dice.range(-0.06, 0.06) * fh);
    let zoom = dice.range(1.04, 1.1);
    let wobble_x = smooth_field(w, h, fw.max(fh) / 6.0, &mut dice);
    let wobble_y = smooth_field(w, h, fw.max(fh) / 6.0, &mut dice);
    let exposure = dice.range(0.9, 1.1);
    let (sin, cos) = angle.sin_cos();
    let (cx, cy) = (fw / 2.0, fh / 2.0);
    let mut out = RgbImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let i = (y * w + x) as usize;
            let dx = (f64::from(x) - cx) / zoom;
            let dy = (f64::from(y) - cy) / zoom;
            let sx =
                cx + cos * dx - sin * dy + shift_x + (f64::from(wobble_x[i]) - 0.5) * fw * 0.01;
            let sy =
                cy + sin * dx + cos * dy + shift_y + (f64::from(wobble_y[i]) - 0.5) * fh * 0.01;
            let (sx, sy) = (sx.clamp(0.0, fw - 1.001), sy.clamp(0.0, fh - 1.001));
            let (x0, y0) = (sx.floor() as u32, sy.floor() as u32);
            let (tx, ty) = (sx.fract(), sy.fract());
            let mut value = [0.0f64; 3];
            for (px, py, wgt) in [
                (x0, y0, (1.0 - tx) * (1.0 - ty)),
                (x0 + 1, y0, tx * (1.0 - ty)),
                (x0, y0 + 1, (1.0 - tx) * ty),
                (x0 + 1, y0 + 1, tx * ty),
            ] {
                let p = original.get_pixel(px.min(w - 1), py.min(h - 1));
                for c in 0..3 {
                    value[c] += f64::from(p.0[c]) * wgt;
                }
            }
            let noise = dice.range(-6.0, 6.0);
            let p = out.get_pixel_mut(x, y);
            for c in 0..3 {
                p.0[c] = (value[c] * exposure + noise).clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Cut to `share` of the area, somewhere in the picture, `aspect` wide to high (`None`: as the
/// original).
pub fn cut_out_of(original: &RgbImage, share: f64, aspect: Option<f64>, seed: u64) -> RgbImage {
    let mut dice = Dice::new(seed);
    let (w, h) = (f64::from(original.width()), f64::from(original.height()));
    let aspect = aspect.unwrap_or(w / h);
    let area = share * w * h;
    let cw = (area * aspect).sqrt().min(w);
    let ch = (area / cw).min(h);
    let x = dice.unit() * (w - cw);
    let y = dice.unit() * (h - ch);
    image::imageops::crop_imm(original, x as u32, y as u32, cw as u32, ch as u32).to_image()
}

/// Straightened: turned by a few degrees and cut so no empty corner shows.
pub fn straightened(original: &RgbImage, seed: u64) -> RgbImage {
    let mut dice = Dice::new(seed);
    let (w, h) = (f64::from(original.width()), f64::from(original.height()));
    let angle = dice.range(2.0, 6.0).to_radians() * if dice.unit() < 0.5 { -1.0 } else { 1.0 };
    let (sin, cos) = angle.sin_cos();
    let keep = 1.0 / (cos.abs() + sin.abs() * (w / h).max(h / w));
    let (cw, ch) = ((w * keep) as u32, (h * keep) as u32);
    let mut out = RgbImage::new(cw.max(1), ch.max(1));
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let dx = f64::from(x) - f64::from(cw) / 2.0;
        let dy = f64::from(y) - f64::from(ch) / 2.0;
        let sx = (w / 2.0 + cos * dx - sin * dy).clamp(0.0, w - 1.001);
        let sy = (h / 2.0 + sin * dx + cos * dy).clamp(0.0, h - 1.001);
        let (x0, y0) = (sx as u32, sy as u32);
        let (tx, ty) = (sx.fract(), sy.fract());
        for (c, channel) in pixel.0.iter_mut().enumerate() {
            let at = |px: u32, py: u32| {
                f64::from(
                    original
                        .get_pixel(px.min(original.width() - 1), py.min(original.height() - 1))
                        .0[c],
                )
            };
            let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1, y0) * tx;
            let bottom = at(x0, y0 + 1) * (1.0 - tx) + at(x0 + 1, y0 + 1) * tx;
            *channel = (top * (1.0 - ty) + bottom * ty).round() as u8;
        }
    }
    out
}

/// A filter as an app applies it: warmer, more contrast.
pub fn filtered(original: &RgbImage) -> RgbImage {
    let mut out = original.clone();
    for p in out.pixels_mut() {
        for (c, gain) in [1.12, 1.0, 0.86].into_iter().enumerate() {
            let v = (f64::from(p.0[c]) - 128.0) * 1.18 + 128.0;
            p.0[c] = (v * gain).clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// A line of words and a sticker put on top.
pub fn with_sticker(original: &RgbImage, seed: u64) -> RgbImage {
    let mut dice = Dice::new(seed);
    let mut out = original.clone();
    let (w, h) = (out.width(), out.height());
    let unit = (w.min(h) / 14).max(6);
    let top = (dice.range(0.05, 0.75) * f64::from(h)) as u32;
    fill(&mut out, w / 8, top, w * 3 / 4, unit * 2, [250, 250, 250]);
    words(
        &mut out,
        w / 6,
        top + unit / 2,
        w / 2,
        unit,
        [10, 10, 10],
        &mut dice,
    );
    let (x, y) = (
        (dice.range(0.1, 0.7) * f64::from(w)) as u32,
        (dice.range(0.1, 0.7) * f64::from(h)) as u32,
    );
    fill(&mut out, x, y, unit * 3, unit * 3, [240, 190, 20]);
    out
}

/// A screenshot and where the photo is in it (pixels).
pub struct Screenshot {
    pub image: RgbImage,
    pub photo: Rect,
}

fn fill(image: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, colour: [u8; 3]) {
    for yy in y..(y + h).min(image.height()) {
        for xx in x..(x + w).min(image.width()) {
            image.put_pixel(xx, yy, Rgb(colour));
        }
    }
}

/// A line of made-up words (thin strokes of different heights, like letters).
fn words(
    image: &mut RgbImage,
    x: u32,
    y: u32,
    width: u32,
    size: u32,
    colour: [u8; 3],
    dice: &mut Dice,
) {
    let mut at = x;
    while at < x + width {
        let word = 3 + dice.below(8) as u32;
        for _ in 0..word {
            let stroke = (size / 8).max(2);
            let tall = if dice.unit() < 0.3 {
                size
            } else {
                size * 2 / 3
            };
            fill(image, at, y + size - tall, stroke, tall, colour);
            if dice.unit() < 0.5 {
                fill(image, at, y + size - tall, size / 2, stroke, colour);
            }
            at += size / 2 + stroke;
        }
        at += size;
    }
}

fn icon(image: &mut RgbImage, cx: u32, cy: u32, r: u32, colour: [u8; 3]) {
    let r2 = (r * r) as i64;
    for y in cy.saturating_sub(r)..cy + r {
        for x in cx.saturating_sub(r)..cx + r {
            let d = (i64::from(x) - i64::from(cx)).pow(2) + (i64::from(y) - i64::from(cy)).pow(2);
            if d <= r2 && d >= r2 * 2 / 3 && x < image.width() && y < image.height() {
                image.put_pixel(x, y, Rgb(colour));
            }
        }
    }
}

/// The app around: status bar, title, a row of buttons and a tab bar.
fn chrome(image: &mut RgbImage, dark: bool, dice: &mut Dice) -> (u32, u32) {
    let (w, h) = (image.width(), image.height());
    let ink = if dark { [235, 235, 240] } else { [20, 20, 24] };
    let unit = w / 30;
    words(image, unit * 2, unit, unit * 4, unit, ink, dice);
    for i in 0..3 {
        icon(image, w - unit * (3 + 2 * i), unit * 3 / 2, unit / 2, ink);
    }
    words(image, unit * 2, unit * 5, w / 2, unit * 3 / 2, ink, dice);
    icon(image, w - unit * 3, unit * 6, unit, ink);
    let bar = h - unit * 6;
    for i in 0..5 {
        icon(
            image,
            unit * 3 + i * (w - unit * 6) / 4,
            bar + unit * 2,
            unit,
            ink,
        );
        words(
            image,
            unit + i * (w - unit * 6) / 4,
            bar + unit * 4,
            unit * 4,
            unit / 2,
            ink,
            dice,
        );
    }
    (unit * 9, bar)
}

/// `shown` as an app shows it on a phone screen of `width` × `height`.
pub fn screenshot(shown: &RgbImage, width: u32, height: u32, dark: bool, seed: u64) -> Screenshot {
    let mut dice = Dice::new(seed);
    let background = if dark { [0, 0, 0] } else { [255, 255, 255] };
    let mut image = RgbImage::from_pixel(width, height, Rgb(background));
    let (top, bottom) = chrome(&mut image, dark, &mut dice);
    // Full width, or with a margin; below the title, or in the middle.
    let margin = if dice.unit() < 0.5 { 0 } else { width / 15 };
    let pw = width - 2 * margin;
    let ph = (f64::from(pw) * f64::from(shown.height()) / f64::from(shown.width())).round() as u32;
    let ph = ph.min(bottom - top - width / 6);
    let pw = (f64::from(ph) * f64::from(shown.width()) / f64::from(shown.height())).round() as u32;
    let x = (width - pw) / 2;
    let y = if dice.unit() < 0.5 {
        top + width / 30
    } else {
        top + (bottom - top - ph) / 2
    };
    let photo = resized(shown, pw, ph);
    image::imageops::overlay(&mut image, &photo, i64::from(x), i64::from(y));
    // A caption under it.
    let ink = if dark { [235, 235, 240] } else { [20, 20, 24] };
    let unit = width / 30;
    let below = y + ph + unit;
    if below + unit * 4 < bottom {
        words(
            &mut image,
            unit * 2,
            below,
            width - unit * 4,
            unit,
            ink,
            &mut dice,
        );
        if below + unit * 6 < bottom {
            words(
                &mut image,
                unit * 2,
                below + unit * 2,
                width / 2,
                unit,
                ink,
                &mut dice,
            );
        }
    }
    Screenshot {
        image,
        photo: Rect {
            x: f64::from(x),
            y: f64::from(y),
            width: f64::from(pw),
            height: f64::from(ph),
        },
    }
}

/// A screen of text and icons only (settings, a chat).
pub fn screenshot_without_photo(width: u32, height: u32, seed: u64) -> RgbImage {
    let mut dice = Dice::new(seed);
    let mut image = RgbImage::from_pixel(width, height, Rgb([242, 242, 247]));
    let (top, bottom) = chrome(&mut image, false, &mut dice);
    let unit = width / 30;
    let mut y = top + unit;
    while y + unit * 4 < bottom {
        fill(
            &mut image,
            unit,
            y,
            width - 2 * unit,
            unit * 4,
            [255, 255, 255],
        );
        icon(&mut image, unit * 3, y + unit * 2, unit, [0, 122, 255]);
        words(
            &mut image,
            unit * 5,
            y + unit * 3 / 2,
            width / 2,
            unit,
            [20, 20, 24],
            &mut dice,
        );
        y += unit * 5;
    }
    image
}
