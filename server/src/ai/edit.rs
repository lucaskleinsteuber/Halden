//! The image work of the small models: cutting out the subject (BiRefNet) and filling in what was
//! painted over (LaMa). Both keep the photo's full size: the models see a small copy, and only
//! what they decide is carried back, softly, into the full picture.

use anyhow::{Context, Result, bail};
use image::{GrayImage, Luma, Rgb, RgbImage, RgbaImage, imageops::FilterType};
use ort::{session::Session, value::Tensor};

/// BiRefNet looks at the photo at this size.
const CUT_OUT_SIZE: u32 = 1024;
/// LaMa works on this square.
const ERASE_SIZE: u32 = 512;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

fn err(error: ort::Error) -> anyhow::Error {
    anyhow::anyhow!("{error}")
}

/// Planar RGB floats (NCHW) of `image` at `size`×`size`, through `map` per channel value.
fn planar(image: &RgbImage, size: u32, map: impl Fn(usize, f32) -> f32) -> Vec<f32> {
    let small = image::imageops::resize(image, size, size, FilterType::Triangle);
    let plane = (size * size) as usize;
    let mut data = vec![0f32; 3 * plane];
    for (i, pixel) in small.pixels().enumerate() {
        for c in 0..3 {
            data[c * plane + i] = map(c, f32::from(pixel[c]) / 255.0);
        }
    }
    data
}

/// How sure the model is that each pixel belongs to the subject (0–255), at the photo's size.
pub fn subject_mask(session: &mut Session, image: &RgbImage) -> Result<GrayImage> {
    let size = CUT_OUT_SIZE;
    let input = planar(image, size, |c, v| (v - MEAN[c]) / STD[c]);
    let tensor =
        Tensor::from_array(([1usize, 3, size as usize, size as usize], input)).map_err(err)?;
    let outputs = session.run(ort::inputs![tensor]).map_err(err)?;
    // The last output is the finest map.
    let last = outputs
        .len()
        .checked_sub(1)
        .context("the model gave nothing back")?;
    let (shape, values) = outputs[last].try_extract_tensor::<f32>().map_err(err)?;
    let (h, w) = match shape.as_ref() {
        [.., h, w] => (*h as u32, *w as u32),
        _ => bail!("unexpected output shape {shape:?}"),
    };
    if (h * w) as usize != values.len() {
        bail!("unexpected output size");
    }
    // Logits, or already 0..1 (some exports end with a sigmoid).
    let squashed = values.iter().any(|v| *v < 0.0 || *v > 1.0);
    let small = GrayImage::from_fn(w, h, |x, y| {
        let v = values[(y * w + x) as usize];
        let p = if squashed {
            1.0 / (1.0 + (-v).exp())
        } else {
            v
        };
        Luma([(p.clamp(0.0, 1.0) * 255.0).round() as u8])
    });
    Ok(image::imageops::resize(
        &small,
        image.width(),
        image.height(),
        FilterType::CatmullRom,
    ))
}

/// What the cut-out stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Backdrop {
    /// Nothing: a PNG with transparency.
    Transparent,
    /// A colour.
    Color { red: u8, green: u8, blue: u8 },
    /// The photo itself, blurred.
    Blurred,
}

/// The subject on its backdrop. Transparent gives RGBA, the others RGB in the same buffer.
pub fn cut_out(image: &RgbImage, mask: &GrayImage, backdrop: Backdrop) -> RgbaImage {
    let blurred = matches!(backdrop, Backdrop::Blurred).then(|| {
        // Blurring a small copy and scaling it up is as good and much faster.
        let shrink = (image.width().max(image.height()) / 256).max(1);
        let small = image::imageops::resize(
            image,
            (image.width() / shrink).max(1),
            (image.height() / shrink).max(1),
            FilterType::Triangle,
        );
        let small = image::imageops::blur(&small, 6.0);
        image::imageops::resize(&small, image.width(), image.height(), FilterType::Triangle)
    });
    RgbaImage::from_fn(image.width(), image.height(), |x, y| {
        let Rgb([r, g, b]) = *image.get_pixel(x, y);
        let a = mask.get_pixel(x, y)[0];
        match backdrop {
            Backdrop::Transparent => image::Rgba([r, g, b, a]),
            Backdrop::Color { red, green, blue } => {
                image::Rgba([mix(red, r, a), mix(green, g, a), mix(blue, b, a), 255])
            }
            Backdrop::Blurred => {
                let Rgb([br, bg, bb]) = *blurred.as_ref().expect("made above").get_pixel(x, y);
                image::Rgba([mix(br, r, a), mix(bg, g, a), mix(bb, b, a), 255])
            }
        }
    })
}

fn mix(under: u8, over: u8, alpha: u8) -> u8 {
    let a = u16::from(alpha);
    ((u16::from(over) * a + u16::from(under) * (255 - a) + 127) / 255) as u8
}

/// The smallest box around everything painted (mask > 0): x, y, width, height.
fn painted_box(mask: &GrayImage) -> Option<(u32, u32, u32, u32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, pixel) in mask.enumerate_pixels() {
        if pixel[0] > 0 {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    (x0 != u32::MAX).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1))
}

/// A square around the painted box with room for what the model needs to see, inside the
/// photo: x, y, side.
fn erase_window(width: u32, height: u32, painted: (u32, u32, u32, u32)) -> (u32, u32, u32) {
    let (x, y, w, h) = painted;
    let side = (w.max(h) * 2).max(ERASE_SIZE).min(width.min(height)).max(1);
    let cx = x + w / 2;
    let cy = y + h / 2;
    let left = cx.saturating_sub(side / 2).min(width - side);
    let top = cy.saturating_sub(side / 2).min(height - side);
    (left, top, side)
}

/// Fills in what is painted in `mask` (white = remove) with what should be behind it. Only the
/// painted part and a soft edge around it change; every other pixel stays exactly as it was.
pub fn erase(session: &mut Session, image: &RgbImage, mask: &GrayImage) -> Result<RgbImage> {
    if mask.dimensions() != image.dimensions() {
        bail!("the mask must be as big as the photo");
    }
    let Some(painted) = painted_box(mask) else {
        return Ok(image.clone());
    };
    // Grow the mask a little: edges of objects (shadows, halos) go too.
    let grown = image::imageops::blur(mask, 3.0);
    let (left, top, side) = erase_window(image.width(), image.height(), painted);
    let crop = image::imageops::crop_imm(image, left, top, side, side).to_image();
    let crop_mask = image::imageops::crop_imm(&grown, left, top, side, side).to_image();

    let size = ERASE_SIZE as usize;
    let picture = planar(&crop, ERASE_SIZE, |_, v| v);
    let small_mask =
        image::imageops::resize(&crop_mask, ERASE_SIZE, ERASE_SIZE, FilterType::Triangle);
    let mask_data: Vec<f32> = small_mask
        .pixels()
        .map(|p| if p[0] > 8 { 1.0 } else { 0.0 })
        .collect();
    let picture = Tensor::from_array(([1usize, 3, size, size], picture)).map_err(err)?;
    let mask_tensor = Tensor::from_array(([1usize, 1, size, size], mask_data)).map_err(err)?;
    let outputs = session
        .run(ort::inputs![picture, mask_tensor])
        .map_err(err)?;
    let (shape, values) = outputs[0].try_extract_tensor::<f32>().map_err(err)?;
    if values.len() != 3 * size * size {
        bail!("unexpected output shape {shape:?}");
    }
    // Some exports give 0..1, others 0..255.
    let scale = if values.iter().any(|v| *v > 1.5) {
        1.0
    } else {
        255.0
    };
    let plane = size * size;
    let filled = RgbImage::from_fn(ERASE_SIZE, ERASE_SIZE, |x, y| {
        let i = (y as usize) * size + x as usize;
        let c = |n: usize| (values[n * plane + i] * scale).round().clamp(0.0, 255.0) as u8;
        Rgb([c(0), c(1), c(2)])
    });
    let filled = image::imageops::resize(&filled, side, side, FilterType::CatmullRom);

    let mut out = image.clone();
    for y in 0..side {
        for x in 0..side {
            let a = crop_mask.get_pixel(x, y)[0];
            if a == 0 {
                continue;
            }
            let (px, py) = (left + x, top + y);
            let Rgb([r, g, b]) = *image.get_pixel(px, py);
            let Rgb([fr, fg, fb]) = *filled.get_pixel(x, y);
            out.put_pixel(px, py, Rgb([mix(r, fr, a), mix(g, fg, a), mix(b, fb, a)]));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_erase_window_stays_inside_the_photo() {
        assert_eq!(erase_window(4000, 3000, (10, 10, 20, 20)), (0, 0, 512));
        assert_eq!(
            erase_window(4000, 3000, (3990, 2990, 10, 10)),
            (3488, 2488, 512)
        );
        // A big object gets twice its size, at most the photo's shorter side.
        assert_eq!(
            erase_window(4000, 3000, (1000, 1000, 1000, 400)),
            (500, 200, 2000)
        );
        assert_eq!(erase_window(4000, 3000, (0, 0, 4000, 3000)), (500, 0, 3000));
        // Photos smaller than the model's square.
        assert_eq!(erase_window(300, 200, (10, 10, 5, 5)), (0, 0, 200));
    }

    #[test]
    fn backdrops_blend_by_the_mask() {
        let image = RgbImage::from_pixel(4, 1, Rgb([200, 100, 50]));
        let mask = GrayImage::from_raw(4, 1, vec![0, 128, 255, 255]).unwrap();
        let clear = cut_out(&image, &mask, Backdrop::Transparent);
        assert_eq!(clear.get_pixel(0, 0)[3], 0);
        assert_eq!(clear.get_pixel(2, 0).0, [200, 100, 50, 255]);
        let white = cut_out(
            &image,
            &mask,
            Backdrop::Color {
                red: 255,
                green: 255,
                blue: 255,
            },
        );
        assert_eq!(white.get_pixel(0, 0).0, [255, 255, 255, 255]);
        assert_eq!(white.get_pixel(1, 0).0, [227, 177, 152, 255]);
        assert_eq!(white.get_pixel(3, 0).0, [200, 100, 50, 255]);
    }

    #[test]
    fn nothing_painted_changes_nothing() {
        assert_eq!(painted_box(&GrayImage::new(5, 5)), None);
        let mut mask = GrayImage::new(5, 5);
        mask.put_pixel(1, 2, Luma([255]));
        mask.put_pixel(3, 4, Luma([10]));
        assert_eq!(painted_box(&mask), Some((1, 2, 3, 3)));
    }

    /// With real models (`HALDEN_TEST_MODELS` = a models folder with birefnet-lite and lama):
    /// a red square on a grey ground is cut out, and erased again.
    #[test]
    fn real_models_cut_out_and_erase() {
        let Some(dir) = std::env::var_os("HALDEN_TEST_MODELS").map(std::path::PathBuf::from) else {
            return;
        };
        let sessions = super::super::onnx::Sessions::default();
        let mut image = RgbImage::from_pixel(1600, 1200, Rgb([128, 128, 128]));
        for y in 400..800 {
            for x in 600..1000 {
                image.put_pixel(x, y, Rgb([220, 30, 30]));
            }
        }
        let birefnet = sessions
            .get(&dir.join("birefnet-lite/birefnet-lite.onnx"), 4)
            .unwrap();
        let started = std::time::Instant::now();
        let mask = subject_mask(&mut birefnet.lock().unwrap(), &image).unwrap();
        eprintln!("cut out in {:?}", started.elapsed());
        assert!(
            mask.get_pixel(800, 600)[0] > 200,
            "the square is the subject"
        );
        assert!(mask.get_pixel(50, 50)[0] < 50, "the ground is not");

        let mut paint = GrayImage::new(1600, 1200);
        for y in 380..820 {
            for x in 580..1020 {
                paint.put_pixel(x, y, Luma([255]));
            }
        }
        let lama = sessions.get(&dir.join("lama/lama.onnx"), 4).unwrap();
        let started = std::time::Instant::now();
        let erased = erase(&mut lama.lock().unwrap(), &image, &paint).unwrap();
        eprintln!("erased in {:?}", started.elapsed());
        let Rgb([r, g, b]) = *erased.get_pixel(800, 600);
        assert!(
            r < 170 && (i16::from(r) - i16::from(g)).abs() < 40,
            "grey again: {r} {g} {b}"
        );
        assert_eq!(
            erased.get_pixel(10, 10),
            image.get_pixel(10, 10),
            "far away nothing changes"
        );
    }
}
