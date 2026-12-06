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
    /// Cutting out the subject: everything else becomes transparent.
    Background,
    /// Filling in what was painted over (removing objects).
    Erase,
    /// Changing a photo by a written instruction ("make her dress yellow").
    Prompt,
    /// Finding faces and telling people apart.
    Faces,
    /// Making photos searchable in plain words ("dog on the beach"): a picture and a text
    /// network that describe both in the same numbers.
    Search,
    /// Reading the text in photos (receipts, signs, screenshots, documents).
    Text,
}

impl Task {
    pub const ALL: [Task; 6] = [
        Task::Background,
        Task::Erase,
        Task::Prompt,
        Task::Faces,
        Task::Search,
        Task::Text,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Erase => "erase",
            Self::Prompt => "prompt",
            Self::Faces => "faces",
            Self::Search => "search",
            Self::Text => "text",
        }
    }

    /// Whether someone asks for it on a photo (an edit that makes a version), rather than the
    /// server doing it by itself for every photo.
    pub fn is_edit(self) -> bool {
        matches!(self, Self::Background | Self::Erase | Self::Prompt)
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|task| task.as_str() == text)
    }
}

/// How a model's files are run: ONNX Runtime in the server, or GGUF files by `halden-imagegen`
/// (stable-diffusion.cpp), which runs in a process of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Format {
    Onnx,
    Gguf,
}

/// What a file is to the model (big image models come in several parts).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Role {
    /// The model itself (for ONNX the only file).
    Main,
    /// A second network of the same model (the face recogniser next to the face finder).
    Second,
    /// The text encoder of an image model.
    TextEncoder,
    /// The vision projector the text encoder needs to look at the photo.
    Vision,
    /// The image decoder (VAE).
    Decoder,
    /// A small add-on that makes the model need fewer steps.
    Lora,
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
    /// Graphics memory it needs to run on a graphics card (`None`: too small to be worth it).
    pub gpu_bytes: Option<u64>,
    /// Steps a run takes; the time on a processor grows with it.
    pub steps: u32,
    /// Fetched without asking and used unless the owner picks another (the face model).
    pub builtin: bool,
    /// Extra options for `halden-imagegen` (sampling), for GGUF image models.
    pub args: &'static [&'static str],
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

macro_rules! hf {
    ($repo:literal, $file:literal) => {
        concat!("https://huggingface.co/", $repo, "/resolve/main/", $file)
    };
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

const QWEN_VAE: File = file(
    Role::Decoder,
    "qwen-image-2.1-vae.safetensors",
    hf!(
        "Comfy-Org/Qwen-Image-2.1",
        "vae/qwen_image_2.1_vae_bf16.safetensors"
    ),
    "bb21f7473051e1ac368515dd3f2e15cd44d7a11748ee8823e1ddca3e4876b7c9",
    675_509_688,
);
const QWEN_VISION_F16: File = file(
    Role::Vision,
    "qwen3-vl-8b-mmproj-f16.gguf",
    hf!(
        "Qwen/Qwen3-VL-8B-Instruct-GGUF",
        "mmproj-Qwen3VL-8B-Instruct-F16.gguf"
    ),
    "ca524100ebf825c9a870db1c580d03879e0da0ab2541697e2458e64891cf9d38",
    1_159_029_824,
);
const QWEN_VISION_Q8: File = file(
    Role::Vision,
    "qwen3-vl-8b-mmproj-q8_0.gguf",
    hf!(
        "Qwen/Qwen3-VL-8B-Instruct-GGUF",
        "mmproj-Qwen3VL-8B-Instruct-Q8_0.gguf"
    ),
    "c6ba85508d82f42590e6eb77d5340369ab6fecf107a7561d809523d8aa5f3bfd",
    752_289_728,
);
const QWEN_TEXT_Q2: File = file(
    Role::TextEncoder,
    "qwen3-vl-8b-q2_k.gguf",
    hf!(
        "unsloth/Qwen3-VL-8B-Instruct-GGUF",
        "Qwen3-VL-8B-Instruct-Q2_K.gguf"
    ),
    "28d318051c511f78d9584093b1d54ce3e5e380df7896d5d451310f600ccf8220",
    3_281_734_496,
);
const QWEN_TEXT_Q4: File = file(
    Role::TextEncoder,
    "qwen3-vl-8b-q4_k_m.gguf",
    hf!(
        "Qwen/Qwen3-VL-8B-Instruct-GGUF",
        "Qwen3VL-8B-Instruct-Q4_K_M.gguf"
    ),
    "67d1659bfe71b89d50b45a4ad1a9e5b997e5bb16ce5da66a6a6167abd569e9e2",
    5_027_784_800,
);
const QWEN_TEXT_Q8: File = file(
    Role::TextEncoder,
    "qwen3-vl-8b-q8_0.gguf",
    hf!(
        "Qwen/Qwen3-VL-8B-Instruct-GGUF",
        "Qwen3VL-8B-Instruct-Q8_0.gguf"
    ),
    "0d264b3941185d00a74f75c4245521dae088ff1efc90ab8d1754e83f5844adb0",
    8_709_519_456,
);
const QWEN_TEXT_F16: File = file(
    Role::TextEncoder,
    "qwen3-vl-8b-f16.gguf",
    hf!(
        "Qwen/Qwen3-VL-8B-Instruct-GGUF",
        "Qwen3VL-8B-Instruct-F16.gguf"
    ),
    "2715c1a097f1943fb88ad59c7c0e9288a7a50c84d60cf18c6227bd9a40520972",
    16_388_044_896,
);

/// Sampling for Qwen Image 2.1 Turbo (8 steps) and the full model.
const TURBO_ARGS: &[&str] = &[
    "--sigmas",
    "qwen-image-2.1-turbo",
    "--steps",
    "8",
    "--cfg-scale",
    "1.0",
    "--sampling-method",
    "euler",
];
const FULL_ARGS: &[&str] = &[
    "--steps",
    "30",
    "--cfg-scale",
    "6.0",
    "--sampling-method",
    "euler",
];
const QWEN_LICENSE: &str = "Qwen Research License";

const fn qwen(
    id: &'static str,
    name: &'static str,
    about: &'static str,
    files: &'static [File],
    ram_gb: u64,
    steps: u32,
    args: &'static [&'static str],
) -> Model {
    Model {
        id,
        task: Task::Prompt,
        name,
        about,
        license: QWEN_LICENSE,
        commercial_use: false,
        format: Format::Gguf,
        files,
        ram_bytes: ram_gb * GB,
        gpu_bytes: Some(ram_gb * GB * 3 / 4),
        steps,
        builtin: false,
        args,
    }
}

/// Everything Halden suggests, best first within each task.
pub const MODELS: &[Model] = &[
    Model {
        id: "birefnet-lite",
        task: Task::Background,
        name: "BiRefNet lite",
        about: "Clean cut-outs, also of hair and fine edges. Fast enough for a processor.",
        license: "MIT",
        commercial_use: true,
        format: Format::Onnx,
        files: &[file(
            Role::Main,
            "birefnet-lite.onnx",
            "https://huggingface.co/onnx-community/BiRefNet_lite-ONNX/resolve/main/onnx/model.onnx",
            "5600024376f572a557870a5eb0afb1e5961636bef4e1e22132025467d0f03333",
            224_005_088,
        )],
        ram_bytes: 2 * GB,
        gpu_bytes: Some(2 * GB),
        steps: 1,
        builtin: false,
        args: &[],
    },
    Model {
        id: "lama",
        task: Task::Erase,
        name: "LaMa",
        about: "Fills in what you painted over with what should be behind it. Small and fast.",
        license: "Apache-2.0",
        commercial_use: true,
        format: Format::Onnx,
        files: &[file(
            Role::Main,
            "lama.onnx",
            "https://huggingface.co/Carve/LaMa-ONNX/resolve/main/lama_fp32.onnx",
            "1faef5301d78db7dda502fe59966957ec4b79dd64e16f03ed96913c7a4eb68d6",
            208_044_816,
        )],
        ram_bytes: 2 * GB,
        gpu_bytes: Some(2 * GB),
        steps: 1,
        builtin: false,
        args: &[],
    },
    qwen(
        "qwen-image-2.1-8gb",
        "Qwen Image 2.1 Turbo · for 8 GB",
        "Edits by what you write. The smallest version: rough, but it runs with 8 GB of memory \
         (slowly).",
        &[
            file(
                Role::Main,
                "qwen-image-2.1-turbo-q2_k.gguf",
                hf!(
                    "unsloth/Qwen-Image-2.1-Turbo-GGUF",
                    "qwen-image-2.1-turbo-Q2_K.gguf"
                ),
                "19c0c8aba44d7dbd760e0d916e3eae8dcc285244cbeca98c34aa0e59c32fb709",
                2_466_137_920,
            ),
            QWEN_TEXT_Q2,
            QWEN_VISION_Q8,
            QWEN_VAE,
        ],
        8,
        8,
        TURBO_ARGS,
    ),
    qwen(
        "qwen-image-2.1-16gb",
        "Qwen Image 2.1 Turbo · for 16 GB",
        "Edits by what you write, in 8 steps (4-bit). Good results with 16 GB of memory.",
        &[
            file(
                Role::Main,
                "qwen-image-2.1-turbo-q4_k_m.gguf",
                hf!(
                    "unsloth/Qwen-Image-2.1-Turbo-GGUF",
                    "qwen-image-2.1-turbo-Q4_K_M.gguf"
                ),
                "8940e8b522af886e0c0f5afddf720e82dd223cb9a43580b5f61c4d740452ac20",
                4_199_565_120,
            ),
            QWEN_TEXT_Q4,
            QWEN_VISION_F16,
            QWEN_VAE,
        ],
        16,
        8,
        TURBO_ARGS,
    ),
    qwen(
        "qwen-image-2.1-24gb",
        "Qwen Image 2.1 Turbo · for 24 GB",
        "Edits by what you write, in 8 steps (6-bit): finer detail with 24 GB of memory.",
        &[
            file(
                Role::Main,
                "qwen-image-2.1-turbo-q6_k.gguf",
                hf!(
                    "unsloth/Qwen-Image-2.1-Turbo-GGUF",
                    "qwen-image-2.1-turbo-Q6_K.gguf"
                ),
                "f4560fb47ad863ffed7e32737d3c42988c44bd0c459606777d7ffe2e895d0a70",
                6_271_551_296,
            ),
            QWEN_TEXT_Q8,
            QWEN_VISION_F16,
            QWEN_VAE,
        ],
        24,
        8,
        TURBO_ARGS,
    ),
    qwen(
        "qwen-image-2.1-32gb",
        "Qwen Image 2.1 · for 32 GB",
        "The full model (8-bit, 30 steps): the best edits for a strong machine, best with a \
         graphics card.",
        &[
            file(
                Role::Main,
                "qwen-image-2.1-q8_0.gguf",
                hf!("leejet/Qwen-Image-2.1-GGUF", "qwen_image_2.1-Q8_0.gguf"),
                "f8b244b00937f0e444a40dbf7866460871b89b30142594973b6012d1b471dc0a",
                7_687_155_744,
            ),
            QWEN_TEXT_Q8,
            QWEN_VISION_F16,
            QWEN_VAE,
        ],
        32,
        30,
        FULL_ARGS,
    ),
    qwen(
        "qwen-image-2.1-64gb",
        "Qwen Image 2.1 · for 64 GB",
        "The full model in full precision (30 steps), for big graphics cards.",
        &[
            file(
                Role::Main,
                "qwen-image-2.1-bf16.safetensors",
                hf!(
                    "Comfy-Org/Qwen-Image-2.1",
                    "diffusion_models/qwen_image_2.1_bf16.safetensors"
                ),
                "89f4158d066cc33906a199fca85634f766892dd78f49b6698dabf187ac86c4bc",
                14_230_280_616,
            ),
            QWEN_TEXT_F16,
            QWEN_VISION_F16,
            QWEN_VAE,
        ],
        64,
        30,
        FULL_ARGS,
    ),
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
        gpu_bytes: None,
        steps: 1,
        builtin: true,
        args: &[],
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
        gpu_bytes: None,
        steps: 1,
        builtin: false,
        args: &[],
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
        gpu_bytes: None,
        steps: 1,
        builtin: false,
        args: &[],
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
        gpu_bytes: None,
        steps: 1,
        builtin: true,
        args: &[],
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
        Task::Background => Some("birefnet-lite"),
        Task::Erase => Some("lama"),
        Task::Prompt => None,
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
