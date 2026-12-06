//! Running ONNX models (the small ones: cutting out, erasing, faces) with ONNX Runtime. The
//! library is not built in: the server loads Microsoft's official build (which runs on glibc
//! 2.28 and newer) when it first needs it, from `../lib/halden` next to the program (where the
//! package and the Docker image put it) or from `HALDEN_ONNXRUNTIME`. Without it the server runs
//! as usual; only editing with models says it is missing. Sessions are opened once and kept,
//! since loading takes longer than a run; they run on the lowest-priority background threads.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use ort::{
    environment::Environment,
    session::{
        Session,
        builder::{AutoDevicePolicy, GraphOptimizationLevel},
    },
};

#[cfg(target_os = "macos")]
const LIBRARY: &str = "libonnxruntime.dylib";
#[cfg(not(target_os = "macos"))]
const LIBRARY: &str = "libonnxruntime.so";

/// Where ONNX Runtime is: `HALDEN_ONNXRUNTIME`, else `../lib/halden/` or the folder of the
/// program, else the system's library folders.
pub fn library_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("HALDEN_ONNXRUNTIME").map(PathBuf::from) {
        return path.is_file().then_some(path);
    }
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    let folder = program.parent()?;
    [
        folder.join("../lib/halden").join(LIBRARY),
        folder.join(LIBRARY),
        PathBuf::from("/usr/local/lib/halden").join(LIBRARY),
        PathBuf::from("/usr/lib/halden").join(LIBRARY),
    ]
    .into_iter()
    .find(|path| path.is_file())
}

/// An open session and when it last ran.
struct Open {
    session: Arc<Mutex<Session>>,
    used: Instant,
    /// Never closed for being idle (the owner wants quick searches).
    keep: bool,
}

/// A loaded tokenizer (SigLIP 2's is 34 MB of JSON: read once, not per search).
struct Loaded {
    tokens: Arc<super::embed::TextTokens>,
    used: Instant,
    keep: bool,
}

/// Open sessions by model file. A session runs one image at a time.
#[derive(Clone, Default)]
pub struct Sessions {
    open: Arc<Mutex<HashMap<PathBuf, Open>>>,
    tokenizers: Arc<Mutex<HashMap<PathBuf, Loaded>>>,
    environment: Arc<std::sync::OnceLock<Environment>>,
}

impl Sessions {
    /// The session for a model file, opened the first time.
    pub fn get(&self, path: &Path, threads: usize) -> Result<Arc<Mutex<Session>>> {
        self.get_kept(path, threads, false)
    }

    /// The same; with `keep` it stays open even when it isn't used for a long time.
    pub fn get_kept(&self, path: &Path, threads: usize, keep: bool) -> Result<Arc<Mutex<Session>>> {
        let mut open = self.open.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
        if let Some(entry) = open.get_mut(path) {
            entry.used = Instant::now();
            entry.keep |= keep;
            return Ok(entry.session.clone());
        }
        let session = self
            .builder(threads, GraphOptimizationLevel::Level3)?
            .commit_from_file(path)
            .map_err(|e| anyhow::anyhow!("{e}"))
            .with_context(|| format!("could not load {}", path.display()))?;
        let session = Arc::new(Mutex::new(session));
        open.insert(
            path.to_path_buf(),
            Open {
                session: session.clone(),
                used: Instant::now(),
                keep,
            },
        );
        Ok(session)
    }

    /// The tokenizer in `path` for a search model, read the first time.
    pub fn tokens(
        &self,
        path: &Path,
        spec: super::embed::Spec,
        keep: bool,
    ) -> Result<Arc<super::embed::TextTokens>> {
        let mut loaded = self
            .tokenizers
            .lock()
            .map_err(|_| anyhow::anyhow!("poisoned"))?;
        if let Some(entry) = loaded.get_mut(path) {
            entry.used = Instant::now();
            entry.keep |= keep;
            return Ok(entry.tokens.clone());
        }
        let tokens = Arc::new(super::embed::TextTokens::load(path, spec)?);
        loaded.insert(
            path.to_path_buf(),
            Loaded {
                tokens: tokens.clone(),
                used: Instant::now(),
                keep,
            },
        );
        Ok(tokens)
    }

    /// A session builder with Halden's settings, on the shared ONNX Runtime (loaded the first
    /// time).
    pub fn builder(
        &self,
        threads: usize,
        level: GraphOptimizationLevel,
    ) -> Result<ort::session::builder::SessionBuilder> {
        let environment = match self.environment.get() {
            Some(environment) => environment,
            None => {
                let library = library_path().context(
                    "ONNX Runtime is not installed (libonnxruntime next to the program, see \
                     packaging/onnxruntime.sh)",
                )?;
                let built = ort::init_from(&library)
                    .map_err(|e| anyhow::anyhow!("could not load {}: {e}", library.display()))?
                    .with_name("halden")
                    .with_telemetry(false)
                    .build()
                    .map_err(|e| anyhow::anyhow!("could not start ONNX Runtime: {e}"))?;
                self.environment.get_or_init(|| built)
            }
        };
        Session::builder(environment)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            // Never hand the model to Core ML on its own: compiling a big network for the
            // Neural Engine can take forever. A graphics card is used only when asked for.
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_optimization_level(level)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            // ONNX Runtime warns about every unused weight of some exports (PaddleOCR's): only
            // errors are worth the log.
            .with_log_level(ort::logging::LogLevel::Error)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_intra_threads(threads)
            .map_err(|e| anyhow::anyhow!("{e}"))
    }

    /// Lets go of sessions that have not run for `idle` (a big text model holds more than a
    /// gigabyte while open). Ones still in use elsewhere stay. Returns how many were closed.
    pub fn close_idle(&self, idle: Duration) -> usize {
        let Ok(mut open) = self.open.lock() else {
            return 0;
        };
        let before = open.len();
        open.retain(|_, entry| {
            entry.keep || entry.used.elapsed() < idle || Arc::strong_count(&entry.session) > 1
        });
        if let Ok(mut loaded) = self.tokenizers.lock() {
            loaded.retain(|_, entry| entry.keep || entry.used.elapsed() < idle);
        }
        before - open.len()
    }

    /// How many sessions are open.
    pub fn len(&self) -> usize {
        self.open.lock().map_or(0, |open| open.len())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Lets go of every session (after a model was removed or changed).
    pub fn clear(&self) {
        if let Ok(mut open) = self.open.lock() {
            open.clear();
        }
        if let Ok(mut loaded) = self.tokenizers.lock() {
            loaded.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_open_means_nothing_to_close() {
        let sessions = Sessions::default();
        assert!(sessions.is_empty());
        assert_eq!(sessions.close_idle(Duration::ZERO), 0);
    }
}
