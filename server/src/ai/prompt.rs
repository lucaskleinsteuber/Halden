//! Editing a photo by what is written ("make her dress yellow") with a big image model (Qwen
//! Image 2.1 or the owner's own) through `halden-imagegen`, a build of stable-diffusion.cpp that
//! runs as a process of its own: a model that runs out of memory takes only that process down.
//!
//! The model works on about one megapixel. Only what it really changed is carried back into the
//! photo at full size, softly, so the rest stays exactly as sharp as it was. A painted mask
//! limits the change to that part.

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use image::{GrayImage, Luma, RgbImage, RgbaImage, imageops::FilterType};

use super::{catalog::Role, store::Installed};

/// The model sees the photo at about this many pixels.
const PIXELS: f64 = 1024.0 * 1024.0;
/// A pixel counts as changed when it differs this much (0–255, the largest channel).
const CHANGED: u8 = 28;
/// When more than this share of the photo changed, the edit is the whole picture (a new
/// style, a new light): it is taken as it is, scaled up.
const WHOLE: f64 = 0.6;

/// The program: `ai.imagegen`, else `HALDEN_IMAGEGEN`, else `../lib/halden/halden-imagegen`
/// next to this one, else `halden-imagegen` or `sd-cli` on the path.
pub fn program(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured {
        return path.is_file().then(|| path.to_path_buf());
    }
    if let Some(path) = std::env::var_os("HALDEN_IMAGEGEN").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let here = std::env::current_exe().ok()?.canonicalize().ok()?;
    let folder = here.parent()?;
    let beside = [
        folder.join("../lib/halden/imagegen/halden-imagegen"),
        folder.join("../lib/halden/halden-imagegen"),
        folder.join("halden-imagegen"),
        PathBuf::from("/usr/local/lib/halden/imagegen/halden-imagegen"),
    ];
    if let Some(found) = beside.into_iter().find(|p| p.is_file()) {
        return Some(found);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| [dir.join("halden-imagegen"), dir.join("sd-cli")])
        .find(|p| p.is_file())
}

/// The size the model works at: about a megapixel, sides a multiple of 32.
pub fn working_size(width: u32, height: u32) -> (u32, u32) {
    let scale = (PIXELS / (f64::from(width) * f64::from(height))).sqrt();
    let round = |side: u32| -> u32 {
        let scaled = (f64::from(side) * scale / 32.0).round() as u32 * 32;
        scaled.clamp(256, 2048)
    };
    (round(width), round(height))
}

/// The command line for `halden-imagegen`.
#[allow(clippy::too_many_arguments)]
pub fn arguments(
    model: &Installed,
    models_dir: &Path,
    extra: &[&str],
    input: &Path,
    output: &Path,
    prompt: &str,
    size: (u32, u32),
    threads: usize,
) -> Result<Vec<OsString>> {
    let file = |role: Role| model.file(models_dir, role);
    let main = file(Role::Main).context("the model has no main file")?;
    let mut args: Vec<OsString> = vec!["--diffusion-model".into(), main.into()];
    if let Some(text) = file(Role::TextEncoder) {
        args.extend(["--llm".into(), text.into()]);
    }
    if let Some(vision) = file(Role::Vision) {
        args.extend(["--llm_vision".into(), vision.into()]);
    }
    if let Some(vae) = file(Role::Decoder) {
        args.extend(["--vae".into(), vae.into()]);
    }
    args.extend([
        "-r".into(),
        input.into(),
        "-p".into(),
        prompt.into(),
        "-W".into(),
        size.0.to_string().into(),
        "-H".into(),
        size.1.to_string().into(),
        "-t".into(),
        threads.to_string().into(),
        "-o".into(),
        output.into(),
    ]);
    args.extend(extra.iter().map(OsString::from));
    Ok(args)
}

/// Where the model's picture differs from what it was given (white), grown and softened a
/// little, limited to `limit` when the owner painted one.
pub fn changes(before: &RgbImage, after: &RgbImage, limit: Option<&GrayImage>) -> GrayImage {
    let raw = GrayImage::from_fn(before.width(), before.height(), |x, y| {
        let a = before.get_pixel(x, y).0;
        let b = after.get_pixel(x, y).0;
        let diff = (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0);
        let inside = limit.is_none_or(|m| m.get_pixel(x, y)[0] > 127);
        Luma([if diff >= CHANGED && inside { 255 } else { 0 }])
    });
    // Close small gaps and soften the edge.
    let grown = image::imageops::blur(&raw, 6.0);
    GrayImage::from_fn(raw.width(), raw.height(), |x, y| {
        let v = grown.get_pixel(x, y)[0];
        Luma([(u16::from(v) * 3).min(255) as u8])
    })
}

/// The edit at the photo's full size: the changed parts from the model, the rest untouched.
/// Transparent results (the model was asked for transparency) are taken whole.
pub fn merge(original: &RgbImage, result: &RgbaImage, limit: Option<&GrayImage>) -> MergedEdit {
    let (w, h) = original.dimensions();
    let transparent = result.pixels().any(|p| p[3] < 250);
    if transparent {
        return MergedEdit::Transparent(image::imageops::resize(
            result,
            w,
            h,
            FilterType::CatmullRom,
        ));
    }
    let result_rgb = image::DynamicImage::ImageRgba8(result.clone()).to_rgb8();
    let small_before = image::imageops::resize(
        original,
        result.width(),
        result.height(),
        FilterType::Triangle,
    );
    let small_limit = limit
        .map(|m| image::imageops::resize(m, result.width(), result.height(), FilterType::Triangle));
    let mask = changes(&small_before, &result_rgb, small_limit.as_ref());
    let share = mask.pixels().filter(|p| p[0] > 127).count() as f64
        / f64::from(mask.width() * mask.height());
    let big = image::imageops::resize(&result_rgb, w, h, FilterType::CatmullRom);
    if share > WHOLE && limit.is_none() {
        return MergedEdit::Whole(big);
    }
    let big_mask = image::imageops::resize(&mask, w, h, FilterType::Triangle);
    let mut out = original.clone();
    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let a = u16::from(big_mask.get_pixel(x, y)[0]);
        if a == 0 {
            continue;
        }
        let new = big.get_pixel(x, y).0;
        for c in 0..3 {
            pixel[c] =
                ((u16::from(new[c]) * a + u16::from(pixel[c]) * (255 - a) + 127) / 255) as u8;
        }
    }
    MergedEdit::Parts { image: out, share }
}

pub enum MergedEdit {
    /// Only the changed parts were carried over (`share` of the photo).
    Parts { image: RgbImage, share: f64 },
    /// The whole picture changed.
    Whole(RgbImage),
    /// The model made a transparent picture.
    Transparent(RgbaImage),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_working_size_is_about_a_megapixel_in_steps_of_32() {
        let (w, h) = working_size(4032, 3024);
        assert_eq!((w % 32, h % 32), (0, 0));
        let pixels = f64::from(w * h);
        assert!((0.85e6..1.25e6).contains(&pixels), "{w}x{h}");
        assert!((f64::from(w) / f64::from(h) - 4.0 / 3.0).abs() < 0.05);
        assert_eq!(working_size(100, 100), (1024, 1024));
    }

    #[test]
    fn only_what_changed_is_carried_over() {
        // A grey photo; the model painted a red square and changed nothing else.
        let original =
            RgbImage::from_fn(2000, 1500, |x, _| image::Rgb([100, 100, (x % 200) as u8]));
        let (w, h) = working_size(2000, 1500);
        let small = image::imageops::resize(&original, w, h, FilterType::Triangle);
        let mut result = RgbaImage::from_fn(w, h, |x, y| {
            let p = small.get_pixel(x, y).0;
            image::Rgba([p[0], p[1], p[2], 255])
        });
        for y in 300..500 {
            for x in 300..500 {
                result.put_pixel(x, y, image::Rgba([230, 20, 20, 255]));
            }
        }
        let MergedEdit::Parts { image, share } = merge(&original, &result, None) else {
            panic!("only a part changed");
        };
        assert!(share < 0.1);
        // Far from the square: the photo's own pixels, untouched.
        assert_eq!(image.get_pixel(1900, 1400), original.get_pixel(1900, 1400));
        // In the square (scaled up): red.
        let sx = 400 * 2000 / w;
        let sy = 400 * 1500 / h;
        assert!(image.get_pixel(sx, sy)[0] > 200);

        // Painted elsewhere: the square is left out.
        let mut limit = GrayImage::new(2000, 1500);
        for y in 1200..1500 {
            for x in 1600..2000 {
                limit.put_pixel(x, y, Luma([255]));
            }
        }
        let MergedEdit::Parts { image, .. } = merge(&original, &result, Some(&limit)) else {
            panic!("limited");
        };
        assert_eq!(image.get_pixel(sx, sy), original.get_pixel(sx, sy));
    }

    #[test]
    fn a_new_style_everywhere_is_taken_whole() {
        let original = RgbImage::from_pixel(800, 600, image::Rgb([10, 10, 10]));
        let result = RgbaImage::from_pixel(1024, 768, image::Rgba([240, 240, 240, 255]));
        assert!(matches!(
            merge(&original, &result, None),
            MergedEdit::Whole(_)
        ));
        let clear = RgbaImage::from_pixel(1024, 768, image::Rgba([240, 240, 240, 0]));
        assert!(matches!(
            merge(&original, &clear, None),
            MergedEdit::Transparent(_)
        ));
    }
}
