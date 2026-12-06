//! Search vectors: a picture network and a text network that describe both in the same numbers,
//! so "dog on the beach" lands near photos of dogs on beaches. A photo's vector is worked out
//! once and kept; a search turns the words into a vector and compares (see `library::search`).
//! The models are the OpenCLIP exports Immich uses; what OpenCLIP does around them in Python
//! (scaling the picture, cleaning and cutting the text into tokens) is here.

use std::path::Path;

use anyhow::{Context, Result, bail};
use fast_image_resize::{FilterType, ResizeAlg, ResizeOptions, Resizer};
use image::{DynamicImage, RgbImage};
use ort::{
    session::Session,
    value::{Tensor, TensorElementType, ValueType},
};
use tokenizers::{PaddingDirection, PaddingParams, PaddingStrategy, Tokenizer, TruncationParams};

/// How a picture is brought to the network's size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Resize {
    /// Stretched to a square (SigLIP).
    Squash,
    /// The short side to the size, then the middle cut out (CLIP).
    ShortestThenCrop,
}

/// What a search model expects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spec {
    /// The square the picture network looks at.
    pub size: u32,
    pub resize: Resize,
    pub mean: [f32; 3],
    pub std: [f32; 3],
    /// Tokens the text network reads (padded to exactly this many).
    pub context: usize,
    pub pad_id: u32,
    /// OpenCLIP's "canonicalize": no punctuation, lower case.
    pub canonicalize: bool,
    /// Numbers in a vector.
    pub dims: usize,
    /// A photo matches some words when their vectors' dot product is at least this. Set with
    /// `tests/search_quality.rs` on 273 COCO photos and 55 searches: about 87 % of the right
    /// photos are kept and under 1 % of the others let in (results are ranked, so these sit last).
    pub min_score: f32,
    /// When even the best photo scores under `min_score` (words that say more than the photo
    /// shows, like "dog on a leash"), photos near the best may score this little (see
    /// `library::search::Threshold`). Set with the same test so that every search shows at least
    /// one right photo.
    pub floor: f32,
}

/// The settings of the catalogue's search models (`None` for others: their settings aren't
/// known, so they can't be used for search).
pub fn spec(model: &str) -> Option<Spec> {
    match model {
        "siglip2-b32" => Some(Spec {
            size: 256,
            resize: Resize::Squash,
            mean: [0.5; 3],
            std: [0.5; 3],
            context: 64,
            pad_id: 0,
            canonicalize: true,
            dims: 768,
            min_score: 0.075,
            floor: 0.06,
        }),
        "clip-b32" => Some(Spec {
            size: 224,
            resize: Resize::ShortestThenCrop,
            mean: [0.481_454_7, 0.457_827_5, 0.408_210_7],
            std: [0.268_629_5, 0.261_302_6, 0.275_777_1],
            context: 77,
            pad_id: 49407,
            canonicalize: false,
            dims: 512,
            min_score: 0.245,
            // CLIP's scores lie close together: near the best would let in much more, and
            // `min_score` alone already shows a right photo for every search.
            floor: 0.245,
        }),
        _ => None,
    }
}

fn err(error: ort::Error) -> anyhow::Error {
    anyhow::anyhow!("{error}")
}

/// The picture network's input: `1 × 3 × size × size`, normalised, channels first.
pub fn image_input(image: &RgbImage, spec: &Spec) -> Result<Vec<f32>> {
    let size = spec.size;
    let (w, h) = image.dimensions();
    if w == 0 || h == 0 {
        bail!("the picture is empty");
    }
    let source = DynamicImage::ImageRgb8(image.clone());
    let (scaled_w, scaled_h) = match spec.resize {
        Resize::Squash => (size, size),
        // As torchvision's `Resize(size)`: the shorter side becomes `size`, the longer one is
        // cut to a whole number (not rounded).
        Resize::ShortestThenCrop => {
            let long = |a: u32, b: u32| ((size as f64 * a as f64 / b as f64) as u32).max(size);
            if w <= h {
                (size, long(h, w))
            } else {
                (long(w, h), size)
            }
        }
    };
    let mut scaled = DynamicImage::new_rgb8(scaled_w, scaled_h);
    // Bicubic, as the models were trained with (Pillow's BICUBIC is Catmull-Rom).
    Resizer::new()
        .resize(
            &source,
            &mut scaled,
            &ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::CatmullRom)),
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let scaled = scaled.into_rgb8();
    // As torchvision's `CenterCrop`: Python's `round`, so halves go to the even number.
    let middle = |extra: u32| (extra as f64 / 2.0).round_ties_even() as u32;
    let (left, top) = (middle(scaled_w - size), middle(scaled_h - size));
    let plane = (size * size) as usize;
    let mut data = vec![0f32; 3 * plane];
    for y in 0..size {
        for x in 0..size {
            let pixel = scaled.get_pixel(left + x, top + y);
            let i = (y * size + x) as usize;
            for c in 0..3 {
                data[c * plane + i] = (f32::from(pixel[c]) / 255.0 - spec.mean[c]) / spec.std[c];
            }
        }
    }
    Ok(data)
}

/// Scales a vector to length 1 (so comparing is a dot product).
pub fn normalize(vector: &mut [f32]) {
    let length = vector.iter().map(|v| v * v).sum::<f32>().sqrt();
    if length > 0.0 {
        for v in vector {
            *v /= length;
        }
    }
}

fn first_output(
    session: &mut Session,
    input: ort::session::SessionInputValue<'_>,
) -> Result<Vec<f32>> {
    let outputs = session.run(ort::inputs![input]).map_err(err)?;
    let (_, values) = outputs[0].try_extract_tensor::<f32>().map_err(err)?;
    let mut vector = values.to_vec();
    normalize(&mut vector);
    Ok(vector)
}

/// A photo's search vector.
pub fn embed_image(session: &mut Session, image: &RgbImage, spec: &Spec) -> Result<Vec<f32>> {
    let size = spec.size as usize;
    let input =
        Tensor::from_array(([1usize, 3, size, size], image_input(image, spec)?)).map_err(err)?;
    let vector = first_output(session, input.into())?;
    if vector.len() != spec.dims {
        bail!(
            "the picture network gave {} numbers instead of {}",
            vector.len(),
            spec.dims
        );
    }
    Ok(vector)
}

/// OpenCLIP's text cleaning: whitespace collapsed; with `canonicalize` also without punctuation
/// and in lower case.
pub fn clean(text: &str, canonicalize: bool) -> String {
    let text = if canonicalize {
        text.replace('_', " ")
            .chars()
            .filter(|c| !c.is_ascii_punctuation())
            .collect::<String>()
            .to_lowercase()
    } else {
        text.to_owned()
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cuts text into the tokens a model's text network reads.
pub struct TextTokens {
    tokenizer: Tokenizer,
    spec: Spec,
}

impl TextTokens {
    pub fn load(path: &Path, spec: Spec) -> Result<Self> {
        let mut tokenizer = Tokenizer::from_file(path)
            .map_err(|e| anyhow::anyhow!("{e}"))
            .with_context(|| format!("could not read {}", path.display()))?;
        let pad_token = tokenizer
            .id_to_token(spec.pad_id)
            .context("the tokenizer has no padding token")?;
        tokenizer.with_padding(Some(PaddingParams {
            strategy: PaddingStrategy::Fixed(spec.context),
            direction: PaddingDirection::Right,
            pad_to_multiple_of: None,
            pad_id: spec.pad_id,
            pad_type_id: 0,
            pad_token,
        }));
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: spec.context,
                ..TruncationParams::default()
            }))
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(Self { tokenizer, spec })
    }

    /// Exactly `context` token ids (the model's own start and end marks included).
    pub fn ids(&self, text: &str) -> Result<Vec<u32>> {
        let cleaned = clean(text, self.spec.canonicalize);
        let encoding = self
            .tokenizer
            .encode(cleaned, true)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Ok(encoding.get_ids().to_vec())
    }
}

/// The search vector of some words.
pub fn embed_text(session: &mut Session, tokens: &TextTokens, text: &str) -> Result<Vec<f32>> {
    let ids = tokens.ids(text)?;
    let shape = [1usize, ids.len()];
    let int64 = session.inputs().first().is_some_and(|input| {
        matches!(
            input.dtype(),
            ValueType::Tensor {
                ty: TensorElementType::Int64,
                ..
            }
        )
    });
    let vector = if int64 {
        let ids: Vec<i64> = ids.iter().map(|&id| i64::from(id)).collect();
        first_output(
            session,
            Tensor::from_array((shape, ids)).map_err(err)?.into(),
        )?
    } else {
        let ids: Vec<i32> = ids.iter().map(|&id| id as i32).collect();
        first_output(
            session,
            Tensor::from_array((shape, ids)).map_err(err)?.into(),
        )?
    };
    if vector.len() != tokens.spec.dims {
        bail!(
            "the text network gave {} numbers instead of {}",
            vector.len(),
            tokens.spec.dims
        );
    }
    Ok(vector)
}

/// A vector as stored: little-endian f32.
pub fn to_blob(vector: &[f32]) -> Vec<u8> {
    vector.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn from_blob(blob: &[u8]) -> Vec<f32> {
    blob.as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_text_like_openclip() {
        assert_eq!(
            clean("  A dog,  on the BEACH! ", true),
            "a dog on the beach"
        );
        assert_eq!(clean("snow_man's hat", true), "snow mans hat");
        assert_eq!(
            clean("  A dog,\n on the BEACH! ", false),
            "A dog, on the BEACH!"
        );
        assert_eq!(clean("Straße", true), "straße");
    }

    #[test]
    fn pictures_are_scaled_and_normalised() {
        let spec = spec("clip-b32").unwrap();
        // A wide picture, left half black, right half white: CLIP cuts out the middle square.
        let image = RgbImage::from_fn(400, 200, |x, _| {
            if x < 200 {
                image::Rgb([0, 0, 0])
            } else {
                image::Rgb([255, 255, 255])
            }
        });
        let data = image_input(&image, &spec).unwrap();
        assert_eq!(data.len(), 3 * 224 * 224);
        let at = |c: usize, x: usize, y: usize| data[c * 224 * 224 + y * 224 + x];
        assert!(at(0, 5, 100) < -1.5, "black on the left");
        assert!(at(0, 218, 100) > 1.5, "white on the right");
        let siglip = spec_squash();
        let data = image_input(&image, &siglip).unwrap();
        assert_eq!(data.len(), 3 * 256 * 256);
        assert!((data[0] + 1.0).abs() < 1e-3 && (data[255] - 1.0).abs() < 1e-3);
    }

    fn spec_squash() -> Spec {
        spec("siglip2-b32").unwrap()
    }

    #[test]
    fn vectors_survive_storage_and_have_length_one() {
        let mut vector = vec![3.0, 4.0, 0.0];
        normalize(&mut vector);
        assert_eq!(vector, [0.6, 0.8, 0.0]);
        assert_eq!(from_blob(&to_blob(&vector)), vector);
        let mut zero = vec![0.0; 3];
        normalize(&mut zero);
        assert_eq!(zero, [0.0; 3]);
    }

    /// With the real tokenizers (`HALDEN_TEST_MODELS=<folder>` holding `siglip2-b32/` and
    /// `clip-b32/` as Immich ships them): the ids OpenCLIP gives in Python.
    #[test]
    fn tokens_match_openclip() {
        let Some(root) = std::env::var_os("HALDEN_TEST_MODELS").map(std::path::PathBuf::from)
        else {
            return;
        };
        let siglip = TextTokens::load(
            &root.join("siglip2-b32/tokenizer.json"),
            spec("siglip2-b32").unwrap(),
        )
        .unwrap();
        let ids = siglip.ids("A dog on the beach!").unwrap();
        assert_eq!(ids.len(), 64);
        let end = ids.iter().position(|&id| id == 1).expect("ends with <eos>");
        assert!(ids[end + 1..].iter().all(|&id| id == 0), "then padding");
        assert_eq!(
            &ids[..end],
            siglip.ids("a dog on the beach").unwrap()[..end].as_ref()
        );
        let clip = TextTokens::load(
            &root.join("clip-b32/tokenizer.json"),
            spec("clip-b32").unwrap(),
        )
        .unwrap();
        let ids = clip.ids("a dog").unwrap();
        assert_eq!(ids.len(), 77);
        assert_eq!(&ids[..4], [49406, 320, 1929, 49407]);
    }
}
