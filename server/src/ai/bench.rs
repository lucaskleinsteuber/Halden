//! `halden ai bench`: how fast a model runs on this machine. It loads ONNX files with the same
//! ONNX Runtime and settings the server uses, feeds them inputs of the right size (made-up
//! values: the time a network takes hardly depends on what the picture shows) and reports how
//! long loading and one run take, and how much memory the process needed. Used to pick the
//! models a server suggests, for example on a small processor without AVX.

use std::{
    path::Path,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use ort::{
    session::{Session, SessionInputValue},
    value::{DynValue, Tensor, TensorElementType, ValueType},
};

use super::onnx::Sessions;

/// A fixed size for one input, given as `name=1x3x256x256`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShapeOverride {
    pub input: String,
    pub dims: Vec<usize>,
}

impl std::str::FromStr for ShapeOverride {
    type Err = anyhow::Error;

    fn from_str(text: &str) -> Result<Self> {
        let (input, dims) = text
            .split_once('=')
            .context("give a size as input=1x3x256x256")?;
        let dims = dims
            .split('x')
            .map(|d| d.trim().parse::<usize>().context("sizes are whole numbers"))
            .collect::<Result<Vec<_>>>()?;
        if input.is_empty() || dims.is_empty() || dims.contains(&0) {
            bail!("give a size as input=1x3x256x256");
        }
        Ok(Self {
            input: input.to_owned(),
            dims,
        })
    }
}

/// What one model did.
#[derive(Debug, Clone)]
pub struct Report {
    pub inputs: Vec<(String, Vec<usize>)>,
    pub load: Duration,
    pub first: Duration,
    /// The runs after the first, sorted.
    pub runs: Vec<Duration>,
    /// Highest memory the process used so far, if this system tells.
    pub peak_memory_bytes: Option<u64>,
}

impl Report {
    pub fn median(&self) -> Duration {
        self.runs
            .get(self.runs.len() / 2)
            .copied()
            .unwrap_or(self.first)
    }
}

/// The size an input gets: the override, else the model's own dimensions with the open ones
/// filled in (batch 1, text 64 tokens, pictures 640 pixels).
pub fn input_dims(declared: &[i64], ty: TensorElementType, given: Option<&[usize]>) -> Vec<usize> {
    if let Some(given) = given {
        return given.to_vec();
    }
    let rank = declared.len();
    declared
        .iter()
        .enumerate()
        .map(|(axis, &dim)| {
            if dim > 0 {
                return dim as usize;
            }
            match (ty, rank, axis) {
                (_, _, 0) => 1,
                // Token ids and their mask: [batch, tokens].
                (TensorElementType::Int64 | TensorElementType::Int32, _, _) => 64,
                // Pictures: [batch, channels, height, width].
                (_, 4, 1) => 3,
                (_, 4, _) => 640,
                _ => 64,
            }
        })
        .collect()
}

fn made_up_input(dims: &[usize], ty: TensorElementType) -> Result<DynValue> {
    let count: usize = dims.iter().product();
    let err = |e: ort::Error| anyhow::anyhow!("{e}");
    Ok(match ty {
        TensorElementType::Float32 => {
            // A smooth, picture-like pattern in the range models expect.
            let values: Vec<f32> = (0..count)
                .map(|i| ((i % 251) as f32 / 125.0) - 1.0)
                .collect();
            Tensor::from_array((dims.to_vec(), values))
                .map_err(err)?
                .into_dyn()
        }
        TensorElementType::Int64 => {
            // Token ids: a start token, some words, then padding (small ids exist in every
            // vocabulary).
            let values: Vec<i64> = (0..count).map(|i| (i % 97) as i64 + 1).collect();
            Tensor::from_array((dims.to_vec(), values))
                .map_err(err)?
                .into_dyn()
        }
        TensorElementType::Int32 => {
            let values: Vec<i32> = (0..count).map(|i| (i % 97) as i32 + 1).collect();
            Tensor::from_array((dims.to_vec(), values))
                .map_err(err)?
                .into_dyn()
        }
        TensorElementType::Uint8 => {
            let values: Vec<u8> = (0..count).map(|i| (i % 251) as u8).collect();
            Tensor::from_array((dims.to_vec(), values))
                .map_err(err)?
                .into_dyn()
        }
        other => bail!("inputs of type {other:?} are not supported by the bench"),
    })
}

/// Loads `path` and runs it `runs` times (plus one first run, which is slower).
pub fn bench(
    sessions: &Sessions,
    path: &Path,
    threads: usize,
    runs: usize,
    overrides: &[ShapeOverride],
) -> Result<Report> {
    let started = Instant::now();
    let session = sessions.get(path, threads)?;
    let load = started.elapsed();
    let mut session = session.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
    let (inputs, values) = prepare(&session, overrides)?;
    let once = |session: &mut Session| -> Result<Duration> {
        let feed: Vec<(&str, SessionInputValue<'_>)> = inputs
            .iter()
            .zip(&values)
            .map(|((name, _), value)| (name.as_str(), SessionInputValue::from(value)))
            .collect();
        let started = Instant::now();
        session
            .run(feed)
            .map_err(|e| anyhow::anyhow!("{e}"))
            .with_context(|| format!("running {}", path.display()))?;
        Ok(started.elapsed())
    };
    let first = once(&mut session)?;
    let mut timed = Vec::with_capacity(runs);
    for _ in 0..runs {
        timed.push(once(&mut session)?);
    }
    timed.sort();
    Ok(Report {
        inputs,
        load,
        first,
        runs: timed,
        peak_memory_bytes: peak_memory_bytes(),
    })
}

/// The same, but the model is first saved in ONNX Runtime's own format (optimised once) and then
/// run straight from those bytes, without copying its weights: how the server keeps big models.
pub fn bench_ort_format(
    sessions: &Sessions,
    path: &Path,
    threads: usize,
    runs: usize,
    overrides: &[ShapeOverride],
) -> Result<(Duration, Report)> {
    // Next to the model, kept: a second run measures loading alone, in a fresh process.
    let saved = path.with_extension("ort");
    let started = Instant::now();
    if !saved.exists() {
        sessions
            .builder(
                threads,
                ort::session::builder::GraphOptimizationLevel::Level2,
            )?
            .with_config_entry("session.save_model_format", "ORT")
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_optimized_model_path(&saved)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(path)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    let convert = started.elapsed();
    let bytes = std::fs::read(&saved)?;
    let started = Instant::now();
    let mut session = sessions
        .builder(
            threads,
            ort::session::builder::GraphOptimizationLevel::Level2,
        )?
        .commit_from_memory_directly(&bytes)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let load = started.elapsed();
    let (inputs, values) = prepare(&session, overrides)?;
    let mut times = Vec::with_capacity(runs + 1);
    for _ in 0..=runs {
        let feed: Vec<(&str, SessionInputValue<'_>)> = inputs
            .iter()
            .zip(&values)
            .map(|((name, _), value)| (name.as_str(), SessionInputValue::from(value)))
            .collect();
        let started = Instant::now();
        session.run(feed).map_err(|e| anyhow::anyhow!("{e}"))?;
        times.push(started.elapsed());
    }
    let first = times.remove(0);
    times.sort();
    Ok((
        convert,
        Report {
            inputs,
            load,
            first,
            runs: times,
            peak_memory_bytes: peak_memory_bytes(),
        },
    ))
}

/// How long comparing one query with `count` stored vectors of `dims` numbers takes (the way
/// search compares: a dot product with every photo's vector, best first).
pub fn search(count: usize, dims: usize) -> Duration {
    let stored: Vec<f32> = (0..count * dims)
        .map(|i| ((i % 1009) as f32 / 504.5) - 1.0)
        .collect();
    let query: Vec<f32> = (0..dims).map(|i| ((i % 13) as f32 / 6.5) - 1.0).collect();
    let mut best = Vec::with_capacity(count);
    let started = Instant::now();
    for (index, row) in stored.chunks_exact(dims).enumerate() {
        let score: f32 = row.iter().zip(&query).map(|(a, b)| a * b).sum();
        best.push((score, index));
    }
    best.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    best.truncate(500);
    let took = started.elapsed();
    std::hint::black_box(best);
    took
}

type Prepared = (Vec<(String, Vec<usize>)>, Vec<DynValue>);

fn prepare(session: &Session, overrides: &[ShapeOverride]) -> Result<Prepared> {
    let mut inputs = Vec::new();
    let mut values = Vec::new();
    for outlet in session.inputs() {
        let ValueType::Tensor { ty, shape, .. } = outlet.dtype() else {
            bail!("input {} is not a tensor", outlet.name());
        };
        let given = overrides
            .iter()
            .find(|o| o.input == outlet.name())
            .map(|o| o.dims.as_slice());
        let dims = input_dims(shape, *ty, given);
        values.push(made_up_input(&dims, *ty)?);
        inputs.push((outlet.name().to_owned(), dims));
    }
    Ok((inputs, values))
}

/// The most memory this process has held (Linux: `VmHWM`), else what it holds now.
fn peak_memory_bytes() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        parse_status_kib(&status, "VmHWM:").map(|kib| kib * 1024)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let output = std::process::Command::new("ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .ok()?;
        let kib: u64 = String::from_utf8_lossy(&output.stdout)
            .trim()
            .parse()
            .ok()?;
        Some(kib * 1024)
    }
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn parse_status_kib(text: &str, key: &str) -> Option<u64> {
    text.lines()
        .find(|line| line.starts_with(key))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sizes() {
        let size: ShapeOverride = "pixel_values=1x3x256x256".parse().unwrap();
        assert_eq!(size.input, "pixel_values");
        assert_eq!(size.dims, vec![1, 3, 256, 256]);
        assert!("x=1x0".parse::<ShapeOverride>().is_err());
        assert!("=1x3".parse::<ShapeOverride>().is_err());
        assert!("nothing".parse::<ShapeOverride>().is_err());
    }

    #[test]
    fn fills_in_open_dimensions() {
        use TensorElementType::*;
        assert_eq!(
            input_dims(&[-1, 3, -1, -1], Float32, None),
            [1, 3, 640, 640]
        );
        assert_eq!(
            input_dims(&[1, 3, 256, 256], Float32, None),
            [1, 3, 256, 256]
        );
        assert_eq!(input_dims(&[-1, -1], Int64, None), [1, 64]);
        assert_eq!(input_dims(&[-1, -1], Int64, Some(&[2, 77])), [2, 77]);
    }

    #[test]
    fn reads_peak_memory_from_proc() {
        let status = "Name:\thalden\nVmPeak:\t  900 kB\nVmHWM:\t  4096 kB\n";
        assert_eq!(parse_status_kib(status, "VmHWM:"), Some(4096));
        assert_eq!(parse_status_kib(status, "VmRSS:"), None);
    }
}
