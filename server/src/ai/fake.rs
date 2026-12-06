//! Stand-in models for tests (`ai.fake_models`, set by `HALDEN_FAKE_MODELS=1` in debug builds):
//! search, its API, filters, deleting and accounts can be tested without gigabytes of models.
//! A photo's vector says which colour it mostly is; words become the vectors of the colours they
//! name; the "text in the photo" is a PNG's `Halden-Text` field.

use image::RgbImage;

pub const SEARCH_MODEL: &str = "fake-search";
pub const TEXT_MODEL: &str = "fake-text";
/// Numbers in a stand-in vector.
pub const DIMS: usize = 8;
/// Matches score at least this (a colour shared fully scores 1, none 0).
pub const MIN_SCORE: f32 = 0.5;

const COLOURS: [(&str, [u8; 3]); DIMS] = [
    ("red", [220, 30, 30]),
    ("green", [30, 170, 60]),
    ("blue", [30, 60, 220]),
    ("yellow", [235, 215, 40]),
    ("white", [245, 245, 245]),
    ("black", [15, 15, 15]),
    ("orange", [240, 140, 20]),
    ("purple", [140, 40, 170]),
];

fn one_hot(index: usize) -> Vec<f32> {
    let mut vector = vec![0.0; DIMS];
    vector[index] = 1.0;
    vector
}

/// The colour closest to the picture's average.
pub fn image_vector(image: &RgbImage) -> Vec<f32> {
    let count = u64::from(image.width()) * u64::from(image.height());
    let mut sum = [0u64; 3];
    for pixel in image.pixels() {
        for c in 0..3 {
            sum[c] += u64::from(pixel[c]);
        }
    }
    let mean = sum.map(|s| s as f32 / count.max(1) as f32);
    let distance =
        |rgb: &[u8; 3]| -> f32 { (0..3).map(|c| (mean[c] - f32::from(rgb[c])).powi(2)).sum() };
    let (closest, _) = COLOURS
        .iter()
        .enumerate()
        .min_by(|a, b| distance(&a.1.1).total_cmp(&distance(&b.1.1)))
        .expect("colours");
    one_hot(closest)
}

/// The colours the words name, together (none: all zeros, which matches nothing).
pub fn text_vector(text: &str) -> Vec<f32> {
    let mut vector = vec![0.0; DIMS];
    for word in text.split(|c: char| !c.is_alphabetic()) {
        let word = word.to_lowercase();
        if let Some(index) = COLOURS.iter().position(|(name, _)| *name == word) {
            vector[index] = 1.0;
        }
    }
    super::embed::normalize(&mut vector);
    vector
}

/// The `Halden-Text` field of a PNG (lines separated by `\n`), if it has one.
pub fn read_text(png: &[u8]) -> Option<String> {
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let reader = decoder.read_info().ok()?;
    reader
        .info()
        .uncompressed_latin1_text
        .iter()
        .find(|chunk| chunk.keyword == "Halden-Text")
        .map(|chunk| chunk.text.clone())
        .or_else(|| {
            reader
                .info()
                .utf8_text
                .iter()
                .find(|chunk| chunk.keyword == "Halden-Text")
                .and_then(|chunk| chunk.get_text().ok())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_become_vectors_and_words_find_them() {
        let red = RgbImage::from_pixel(8, 8, image::Rgb([200, 40, 30]));
        let blue = RgbImage::from_pixel(8, 8, image::Rgb([20, 50, 200]));
        let dot = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f32>();
        let query = text_vector("a RED car");
        assert!(dot(&image_vector(&red), &query) >= MIN_SCORE);
        assert!(dot(&image_vector(&blue), &query) < MIN_SCORE);
        assert!(text_vector("dog on the beach").iter().all(|v| *v == 0.0));
    }

    #[test]
    fn reads_the_text_field_of_a_png() {
        let mut out = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut out, 2, 2);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .add_itxt_chunk("Halden-Text".into(), "Stromrechnung\nGrüße aus Köln".into())
                .unwrap();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[255; 12]).unwrap();
        }
        assert_eq!(
            read_text(&out).as_deref(),
            Some("Stromrechnung\nGrüße aus Köln")
        );
        assert_eq!(read_text(b"not a png"), None);
    }
}
