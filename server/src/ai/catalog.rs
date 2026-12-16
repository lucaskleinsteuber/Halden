//! The models Halden suggests. Halden ships none of the big ones: the owner picks one here (or
//! adds their own), and the server downloads it, checking every file against its checksum.
//!
//! Every entry says what it needs, so the apps can show "fits", "slow" or "too big" for this
//! server's hardware (see [`super::hardware`]).

use serde::Serialize;

/// What a model is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Task {
    /// Finding faces and telling people apart.
    Faces,
    /// Making photos searchable in plain words ("dog on the beach"): a picture and a text
    /// network that describe both in the same numbers.
    Search,
    /// Reading the text in photos (receipts, signs, screenshots, documents).
    Text,
}

impl Task {
    pub const ALL: [Task; 3] = [Task::Faces, Task::Search, Task::Text];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Faces => "faces",
            Self::Search => "search",
            Self::Text => "text",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|task| task.as_str() == text)
    }
}

/// How a model's files are run: ONNX Runtime in the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Onnx,
}

/// What a file is to the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// The model itself (for ONNX the only file).
    Main,
    /// A second network of the same model (the face recogniser next to the face finder).
    Second,
    /// The text network of a search model.
    TextEncoder,
    /// How text is cut into the pieces a text network reads (`tokenizer.json`).
    Tokenizer,
    /// The characters a text reader knows (one per line or a YAML list).
    Dictionary,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct File {
    pub role: Role,
    /// The name it gets on disk.
    pub name: &'static str,
    pub url: &'static str,
    /// SHA-256, hex.
    pub sha256: &'static str,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub id: &'static str,
    pub task: Task,
    pub name: &'static str,
    pub about: &'static str,
    /// The licence, as its SPDX name or a short description.
    pub license: &'static str,
    /// False when the licence forbids commercial use (fine for a private library, but the apps
    /// say so).
    pub commercial_use: bool,
    pub format: Format,
    pub files: &'static [File],
    /// Memory it needs to run on the processor.
    pub ram_bytes: u64,
    /// Fetched without asking and used unless the owner picks another (the face model).
    pub builtin: bool,
}

impl Model {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }
}

const GB: u64 = 1_000_000_000;
const MB: u64 = 1_000_000;

const fn file(
    role: Role,
    name: &'static str,
    url: &'static str,
    sha256: &'static str,
    bytes: u64,
) -> File {
    File {
        role,
        name,
        url,
        sha256,
        bytes,
    }
}

/// A file at a fixed commit: repositories that keep changing (new exports, other formats)
/// would otherwise break the checksum.
macro_rules! hf_at {
    ($repo:literal, $commit:literal, $file:literal) => {
        concat!(
            "https://huggingface.co/",
            $repo,
            "/resolve/",
            $commit,
            "/",
            $file
        )
    };
}

/// Everything Halden suggests, best first within each task.
pub const MODELS: &[Model] = &[
    Model {
        id: "yunet-sface",
        task: Task::Faces,
        name: "YuNet + SFace",
        about: "Small and built in: finds faces (also small, tilted and half hidden ones) and \
                recognises people.",
        license: "MIT / Apache-2.0",
        commercial_use: true,
        format: Format::Onnx,
        files: &[
            file(
                Role::Main,
                "yunet.onnx",
                "https://huggingface.co/opencv/face_detection_yunet/resolve/main/face_detection_yunet_2023mar.onnx",
                "8f2383e4dd3cfbb4553ea8718107fc0423210dc964f9f4280604804ed2552fa4",
                232_589,
            ),
            file(
                Role::Second,
                "sface.onnx",
                "https://huggingface.co/opencv/face_recognition_sface/resolve/main/face_recognition_sface_2021dec.onnx",
                "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79",
                38_696_353,
            ),
        ],
        ram_bytes: 300 * MB,
        builtin: true,
    },
    Model {
        id: "siglip2-b32",
        task: Task::Search,
        name: "SigLIP 2 B/32",
        about: "Finds photos by what you type (in English), like \"dog on the beach\". Good \
                matches; the text part holds about 1.3 GB of memory while you search.",
        license: "Apache-2.0",
        commercial_use: true,
        format: Format::Onnx,
        files: &[
            file(
                Role::Main,
                "siglip2-b32-visual.onnx",
                hf_at!(
                    "immich-app/ViT-B-32-SigLIP2-256__webli",
                    "762c736d366fc253e9453021144f9fe71789b075",
                    "visual/model.onnx"
                ),
                "e96b8a3d32ab1b683aa12c45312342b4a10d4befef5f195f5cf84eadf1938696",
                378_359_772,
            ),
            file(
                Role::TextEncoder,
                "siglip2-b32-textual.onnx",
                hf_at!(
                    "immich-app/ViT-B-32-SigLIP2-256__webli",
                    "762c736d366fc253e9453021144f9fe71789b075",
                    "textual/model.onnx"
                ),
                "ba6e09d2dbb3d7ac0f9e2935676db92dceebddfd06c1462b67019caa90eeea20",
                1_129_435_819,
            ),
            file(
                Role::Tokenizer,
                "siglip2-b32-tokenizer.json",
                hf_at!(
                    "immich-app/ViT-B-32-SigLIP2-256__webli",
                    "762c736d366fc253e9453021144f9fe71789b075",
                    "textual/tokenizer.json"
                ),
                "220c63d496e0c14e63eb656c91e0215e926202e4c74b1f089e09f1920d779b04",
                34_362_885,
            ),
        ],
        ram_bytes: 2 * GB,
        builtin: false,
    },
    Model {
        id: "clip-b32",
        task: Task::Search,
        name: "CLIP B/32",
        about: "Finds photos by what you type (in English). Smaller than SigLIP 2 and a little \
                less exact; for servers with little memory.",
        license: "MIT",
        commercial_use: true,
        format: Format::Onnx,
        files: &[
            file(
                Role::Main,
                "clip-b32-visual.onnx",
                hf_at!(
                    "immich-app/ViT-B-32__openai",
                    "a857c8de2c07bbcfa6646adfcf31b798845afa1e",
                    "visual/model.onnx"
                ),
                "33a3df41ceef21acdf371af00f6dd0456ec1f9eba24d03a7720f9c3734e40859",
                351_613_724,
            ),
            file(
                Role::TextEncoder,
                "clip-b32-textual.onnx",
                hf_at!(
                    "immich-app/ViT-B-32__openai",
                    "a857c8de2c07bbcfa6646adfcf31b798845afa1e",
                    "textual/model.onnx"
                ),
                "b80cf0af751533a6712d92247f0ddc0c95208748bc59a1a27f33e67be6864e3b",
                254_193_396,
            ),
            file(
                Role::Tokenizer,
                "clip-b32-tokenizer.json",
                hf_at!(
                    "immich-app/ViT-B-32__openai",
                    "a857c8de2c07bbcfa6646adfcf31b798845afa1e",
                    "textual/tokenizer.json"
                ),
                "6d9109cc838977f3ca94a379eec36aecc7c807e1785cd729660ca2fc0171fb35",
                3_642_073,
            ),
        ],
        ram_bytes: GB,
        builtin: false,
    },
    Model {
        id: "ppocr-v5-latin",
        task: Task::Text,
        name: "PP-OCRv5 (Latin)",
        about: "Small and built in: reads the text in photos (English, German and other \
                languages with Latin letters), so search finds receipts, signs and documents.",
        license: "Apache-2.0",
        commercial_use: true,
        format: Format::Onnx,
        files: &[
            file(
                Role::Main,
                "ppocr-v5-det.onnx",
                hf_at!(
                    "PaddlePaddle/PP-OCRv5_mobile_det_onnx",
                    "e6f4fa85f00e168c862bc462aebca69eef9b3d3d",
                    "inference.onnx"
                ),
                "a431985659dc921974177a95adcfbb90fd9e51989a5e04d70d0b75f597b6e61d",
                4_826_518,
            ),
            file(
                Role::Second,
                "ppocr-v5-latin-rec.onnx",
                hf_at!(
                    "PaddlePaddle/latin_PP-OCRv5_mobile_rec_onnx",
                    "89d3a50e2c27e2e7cceeab0e944c25c807d5db4f",
                    "inference.onnx"
                ),
                "7888113072263cb471b93f66dd5e2ad70548dc526fa1ace760d0d973dd121498",
                8_042_023,
            ),
            file(
                Role::Dictionary,
                "ppocr-v5-latin-rec.yml",
                hf_at!(
                    "PaddlePaddle/latin_PP-OCRv5_mobile_rec_onnx",
                    "89d3a50e2c27e2e7cceeab0e944c25c807d5db4f",
                    "inference.yml"
                ),
                "0bbe984570f597af3638e50bdf2e8276f3ab26a61966096538b3b0d1849f5c84",
                6_817,
            ),
        ],
        ram_bytes: 300 * MB,
        builtin: true,
    },
];

/// The search model a server uses unless the owner picks another (measured on a small
/// processor without AVX, see docs/AI_EDITING.md).
pub const DEFAULT_SEARCH_MODEL: &str = "siglip2-b32";

pub fn find(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.id == id)
}

/// The model a task uses when the owner has picked none (`None`: the task is off until one is
/// installed).
pub fn default_for(task: Task) -> Option<&'static str> {
    match task {
        Task::Faces => Some("yunet-sface"),
        Task::Search => Some(DEFAULT_SEARCH_MODEL),
        Task::Text => Some("ppocr-v5-latin"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_files_are_https() {
        let mut ids = std::collections::HashSet::new();
        for model in MODELS {
            assert!(ids.insert(model.id), "{} twice", model.id);
            assert!(!model.files.is_empty());
            assert!(model.files.iter().any(|f| f.role == Role::Main));
            for file in model.files {
                assert!(file.url.starts_with("https://"), "{}", file.url);
                assert!(!file.name.contains('/') && !file.name.starts_with('.'));
                assert_eq!(file.sha256.len(), 64, "{}", file.name);
                assert!(file.bytes > 0);
            }
        }
    }

    #[test]
    fn defaults_exist_and_fit_their_task() {
        for task in Task::ALL {
            if let Some(id) = default_for(task) {
                assert_eq!(find(id).map(|m| m.task), Some(task));
            }
            assert_eq!(Task::parse(task.as_str()), Some(task));
        }
    }
}
