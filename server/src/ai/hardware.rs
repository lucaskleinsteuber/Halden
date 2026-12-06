//! What this machine has to run models on: memory, and a graphics card if there is one. Only
//! used to tell the owner which models fit; nothing here is sent anywhere.

use serde::Serialize;

use super::catalog::{Format, Model};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GpuKind {
    Nvidia,
    Amd,
    Intel,
    /// Apple's chips: the graphics share the main memory.
    Apple,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub kind: GpuKind,
    pub name: String,
    /// Its own memory (for Apple: the main memory).
    pub memory_bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hardware {
    pub memory_bytes: u64,
    pub cpu_threads: u32,
    /// Instruction sets that make models fast (avx, avx2, avx512f, f16c, fma, neon). A
    /// processor without AVX runs the same models several times slower.
    pub cpu_features: Vec<String>,
    pub gpu: Option<Gpu>,
}

/// How well a model would run here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    /// Runs well.
    Good,
    /// Runs, but a single photo takes minutes (a big model on the processor).
    Slow,
    /// Not enough memory.
    TooBig,
    /// Would take hours: a big image model on a small processor without a graphics card.
    TooSlow,
}

impl Hardware {
    pub fn detect() -> Self {
        let memory_bytes = memory_bytes().unwrap_or(0);
        let cpu_threads = std::thread::available_parallelism()
            .map(|n| u32::try_from(n.get()).unwrap_or(u32::MAX))
            .unwrap_or(1);
        let gpu = nvidia().or_else(drm_gpu).or_else(|| apple(memory_bytes));
        Self {
            memory_bytes,
            cpu_threads,
            cpu_features: cpu_features(),
            gpu,
        }
    }

    /// Whether the processor has AVX (x86) or NEON (ARM): without, models run several times
    /// slower than the suggestions assume.
    pub fn has_vector_units(&self) -> bool {
        self.cpu_features
            .iter()
            .any(|f| f == "avx" || f == "avx2" || f == "neon")
    }

    pub fn fit(&self, model: &Model) -> Fit {
        if let (Some(gpu), Some(needed)) = (&self.gpu, model.gpu_bytes)
            && gpu.memory_bytes >= needed
        {
            return Fit::Good;
        }
        if self.memory_bytes != 0 && self.memory_bytes < model.ram_bytes {
            return Fit::TooBig;
        }
        match model.format {
            // Big image models on a small processor (a Celeron, a Raspberry Pi): hours a photo.
            Format::Gguf if self.cpu_threads <= 4 => Fit::TooSlow,
            // On a bigger processor: they run, slowly.
            Format::Gguf => Fit::Slow,
            Format::Onnx => Fit::Good,
        }
    }
}

#[cfg(target_os = "linux")]
fn memory_bytes() -> Option<u64> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

#[cfg(target_os = "macos")]
fn memory_bytes() -> Option<u64> {
    let output = std::process::Command::new("sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout).trim().parse().ok()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn memory_bytes() -> Option<u64> {
    None
}

/// The features of the processor that matter for running models.
fn cpu_features() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        if cfg!(target_arch = "aarch64") {
            return vec!["neon".to_owned()];
        }
        std::fs::read_to_string("/proc/cpuinfo")
            .map(|text| parse_cpu_flags(&text))
            .unwrap_or_default()
    }
    #[cfg(not(target_os = "linux"))]
    {
        if cfg!(target_arch = "aarch64") {
            vec!["neon".to_owned()]
        } else {
            Vec::new()
        }
    }
}

const INTERESTING_FLAGS: [&str; 6] = ["sse4_2", "avx", "avx2", "fma", "f16c", "avx512f"];

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_cpu_flags(cpuinfo: &str) -> Vec<String> {
    let Some(line) = cpuinfo
        .lines()
        .find(|line| line.starts_with("flags") || line.starts_with("Features"))
    else {
        return Vec::new();
    };
    let flags: Vec<&str> = line
        .split_once(':')
        .map_or("", |(_, rest)| rest)
        .split_whitespace()
        .collect();
    if flags.contains(&"asimd") {
        return vec!["neon".to_owned()];
    }
    INTERESTING_FLAGS
        .iter()
        .filter(|flag| flags.contains(flag))
        .map(|flag| (*flag).to_owned())
        .collect()
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_meminfo(text: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with("MemTotal:"))?;
    let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kib * 1024)
}

/// NVIDIA cards, through their driver's tool.
fn nvidia() -> Option<Gpu> {
    let output = std::process::Command::new("nvidia-smi")
        .args([
            "--query-gpu=name,memory.total",
            "--format=csv,noheader,nounits",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_nvidia(&String::from_utf8_lossy(&output.stdout))
}

/// The biggest card `nvidia-smi` lists (memory in MiB).
fn parse_nvidia(text: &str) -> Option<Gpu> {
    text.lines()
        .filter_map(|line| {
            let (name, mib) = line.rsplit_once(',')?;
            let mib: u64 = mib.trim().parse().ok()?;
            Some(Gpu {
                kind: GpuKind::Nvidia,
                name: name.trim().to_owned(),
                memory_bytes: mib * 1024 * 1024,
            })
        })
        .max_by_key(|gpu| gpu.memory_bytes)
}

/// AMD and Intel cards with their own memory, from the kernel's view of them.
#[cfg(target_os = "linux")]
fn drm_gpu() -> Option<Gpu> {
    let mut best: Option<Gpu> = None;
    for entry in std::fs::read_dir("/sys/class/drm").ok()?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let device = entry.path().join("device");
        let vendor = std::fs::read_to_string(device.join("vendor")).unwrap_or_default();
        let kind = match vendor.trim() {
            "0x1002" => GpuKind::Amd,
            "0x8086" => GpuKind::Intel,
            _ => continue,
        };
        // Built-in graphics without their own memory don't help.
        let Some(memory_bytes) = std::fs::read_to_string(device.join("mem_info_vram_total"))
            .ok()
            .and_then(|text| text.trim().parse::<u64>().ok())
            .filter(|bytes| *bytes >= 2 * 1024 * 1024 * 1024)
        else {
            continue;
        };
        if best
            .as_ref()
            .is_none_or(|gpu| gpu.memory_bytes < memory_bytes)
        {
            best = Some(Gpu {
                kind,
                name: format!("{kind:?} graphics"),
                memory_bytes,
            });
        }
    }
    best
}

#[cfg(not(target_os = "linux"))]
fn drm_gpu() -> Option<Gpu> {
    None
}

fn apple(memory_bytes: u64) -> Option<Gpu> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) && memory_bytes > 0 {
        // The graphics may use about three quarters of the shared memory.
        Some(Gpu {
            kind: GpuKind::Apple,
            name: "Apple silicon".to_owned(),
            memory_bytes: memory_bytes / 4 * 3,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::catalog;

    const GB: u64 = 1_000_000_000;

    #[test]
    fn reads_meminfo() {
        let text = "MemTotal:       16314936 kB\nMemFree:  100 kB\n";
        assert_eq!(parse_meminfo(text), Some(16_314_936 * 1024));
        assert_eq!(parse_meminfo("nothing"), None);
    }

    #[test]
    fn reads_processor_features() {
        let pentium = "processor\t: 0\nflags\t\t: fpu vme sse4_1 sse4_2 popcnt aes rdrand\n";
        assert_eq!(parse_cpu_flags(pentium), ["sse4_2"]);
        let desktop = "flags\t: fpu sse4_2 avx f16c fma avx2 avx512f\n";
        assert_eq!(
            parse_cpu_flags(desktop),
            ["sse4_2", "avx", "avx2", "fma", "f16c", "avx512f"]
        );
        assert_eq!(parse_cpu_flags("Features\t: fp asimd evtstrm\n"), ["neon"]);
        assert!(parse_cpu_flags("nothing").is_empty());
        let without = Hardware {
            memory_bytes: 8 * GB,
            cpu_threads: 4,
            cpu_features: vec!["sse4_2".into()],
            gpu: None,
        };
        assert!(!without.has_vector_units());
    }

    #[test]
    fn picks_the_biggest_nvidia_card() {
        let gpu = parse_nvidia("NVIDIA GeForce RTX 3060, 12288\nNVIDIA GeForce RTX 5090, 32607\n")
            .unwrap();
        assert_eq!(gpu.name, "NVIDIA GeForce RTX 5090");
        assert_eq!(gpu.memory_bytes, 32_607 * 1024 * 1024);
        assert_eq!(parse_nvidia("garbage"), None);
    }

    #[test]
    fn rates_models_for_the_hardware() {
        let cpu_only = Hardware {
            memory_bytes: 32 * GB,
            cpu_threads: 8,
            cpu_features: vec!["avx2".into()],
            gpu: None,
        };
        let small = catalog::find("lama").unwrap();
        let big = catalog::find("qwen-image-2.1-24gb").unwrap();
        assert_eq!(cpu_only.fit(small), Fit::Good);
        assert_eq!(cpu_only.fit(big), Fit::Slow);

        let tiny = Hardware {
            memory_bytes: 8 * GB,
            ..cpu_only.clone()
        };
        assert_eq!(tiny.fit(big), Fit::TooBig);

        let gaming = Hardware {
            gpu: Some(Gpu {
                kind: GpuKind::Nvidia,
                name: "RTX 5090".into(),
                memory_bytes: 32 * GB,
            }),
            ..tiny
        };
        assert_eq!(gaming.fit(big), Fit::Good);

        let celeron = Hardware {
            memory_bytes: 8 * GB,
            cpu_threads: 4,
            cpu_features: vec!["sse4_2".into()],
            gpu: None,
        };
        let smallest = catalog::find("qwen-image-2.1-8gb").unwrap();
        assert_eq!(celeron.fit(smallest), Fit::TooSlow);
        assert_eq!(celeron.fit(small), Fit::Good, "erasing still runs");
    }
}
