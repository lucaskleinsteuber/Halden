//! Running ONNX models (the small ones: cutting out, erasing, faces) with ONNX Runtime, which is
//! built into the server. Sessions are opened once and kept, since loading takes longer than a
//! run; they run on the lowest-priority background threads.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use ort::{
    environment::Environment,
    session::{
        Session,
        builder::{AutoDevicePolicy, GraphOptimizationLevel},
    },
};

/// Open sessions by model file. A session runs one image at a time.
#[derive(Clone, Default)]
pub struct Sessions {
    open: Arc<Mutex<HashMap<PathBuf, Arc<Mutex<Session>>>>>,
    environment: Arc<std::sync::OnceLock<Environment>>,
}

impl Sessions {
    /// The session for a model file, opened the first time.
    pub fn get(&self, path: &Path, threads: usize) -> Result<Arc<Mutex<Session>>> {
        let mut open = self.open.lock().map_err(|_| anyhow::anyhow!("poisoned"))?;
        if let Some(session) = open.get(path) {
            return Ok(session.clone());
        }
        let environment = match self.environment.get() {
            Some(environment) => environment,
            None => {
                let built = ort::init()
                    .with_name("halden")
                    .with_telemetry(false)
                    .build()
                    .map_err(|e| anyhow::anyhow!("could not start ONNX Runtime: {e}"))?;
                self.environment.get_or_init(|| built)
            }
        };
        let session = Session::builder(environment)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            // Never hand the model to Core ML on its own: compiling a big network for the
            // Neural Engine can take forever. A graphics card is used only when asked for.
            .with_auto_device(AutoDevicePolicy::PreferCPU)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .with_intra_threads(threads)
            .map_err(|e| anyhow::anyhow!("{e}"))?
            .commit_from_file(path)
            .map_err(|e| anyhow::anyhow!("{e}"))
            .with_context(|| format!("could not load {}", path.display()))?;
        let session = Arc::new(Mutex::new(session));
        open.insert(path.to_path_buf(), session.clone());
        Ok(session)
    }

    /// Lets go of every session (after a model was removed or changed).
    pub fn clear(&self) {
        if let Ok(mut open) = self.open.lock() {
            open.clear();
        }
    }
}
