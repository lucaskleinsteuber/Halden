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
}

impl Task {
    pub const ALL: [Task; 4] = [Task::Background, Task::Erase, Task::Prompt, Task::Faces];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Background => "background",
            Self::Erase => "erase",
            Self::Prompt => "prompt",
            Self::Faces => "faces",
        }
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

const QWEN_TEXT: File = file(
    Role::TextEncoder,
    "qwen2.5-vl-7b-instruct-q4_k_m.gguf",
    "https://huggingface.co/unsloth/Qwen2.5-VL-7B-Instruct-GGUF/resolve/main/Qwen2.5-VL-7B-Instruct-Q4_K_M.gguf",
    "d16776dcd9a28d42758c2958ed3a752aabf20a305252cd64ff2be72b4a78c503",
    4_683_072_384,
);
const QWEN_VISION: File = file(
    Role::Vision,
    "qwen2.5-vl-7b-mmproj-f16.gguf",
    "https://huggingface.co/unsloth/Qwen2.5-VL-7B-Instruct-GGUF/resolve/main/mmproj-F16.gguf",
    "987dd0733033fb5dd9b124d1ca926ae865572e432384eee7618b2eec3e735e17",
    1_354_163_040,
);
const QWEN_VAE: File = file(
    Role::Decoder,
    "qwen-image-vae.safetensors",
    "https://huggingface.co/Comfy-Org/Qwen-Image/resolve/main/split_files/vae/qwen_image_vae.safetensors",
    "a70580f0213e67967ee9c95f05bb400e8fb08307e017a924bf3441223e023d1f",
    253_806_246,
);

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
    },
    Model {
        id: "qwen-image-edit-q4",
        task: Task::Prompt,
        name: "Qwen-Image-Edit (Q4)",
        about: "Changes a photo by what you write, keeping the rest. Needs a graphics card with \
                16 GB, or much patience on a processor.",
        license: "Apache-2.0",
        commercial_use: true,
        format: Format::Gguf,
        files: &[
            file(
                Role::Main,
                "qwen-image-edit-2509-q4_k_m.gguf",
                "https://huggingface.co/QuantStack/Qwen-Image-Edit-2509-GGUF/resolve/main/Qwen-Image-Edit-2509-Q4_K_M.gguf",
                "08f27cdf3e760edef5136ab0afdb9d3ed7a2799bd730b8d5cd9ecb291d808425",
                13_065_746_976,
            ),
            QWEN_TEXT,
            QWEN_VISION,
            QWEN_VAE,
        ],
        ram_bytes: 24 * GB,
        gpu_bytes: Some(16 * GB),
        steps: 20,
        builtin: false,
    },
    Model {
        id: "qwen-image-edit-q3-fast",
        task: Task::Prompt,
        name: "Qwen-Image-Edit (Q3, fast)",
        about: "Smaller and with a speed-up add-on (8 steps): the one for a server without a \
                graphics card. A little less exact.",
        license: "Apache-2.0",
        commercial_use: true,
        format: Format::Gguf,
        files: &[
            file(
                Role::Main,
                "qwen-image-edit-2509-q3_k_m.gguf",
                "https://huggingface.co/QuantStack/Qwen-Image-Edit-2509-GGUF/resolve/main/Qwen-Image-Edit-2509-Q3_K_M.gguf",
                "8fc24bbc4f818dd767f5219f38b8011bf1f2d196b9d1c3cab8df51f8e9f3bd43",
                9_764_502_048,
            ),
            QWEN_TEXT,
            QWEN_VISION,
            QWEN_VAE,
            file(
                Role::Lora,
                "qwen-image-edit-2509-lightning-8steps.safetensors",
                "https://huggingface.co/lightx2v/Qwen-Image-Lightning/resolve/main/Qwen-Image-Edit-2509/Qwen-Image-Edit-2509-Lightning-8steps-V1.0-bf16.safetensors",
                "b5c48ba90d22294cc4e20ea4a347496e2136295ad438ff79ad4fe841f28d7f72",
                849_608_296,
            ),
        ],
        ram_bytes: 20 * GB,
        gpu_bytes: Some(12 * GB),
        steps: 8,
        builtin: false,
    },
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
    },
];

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
