//! Editing photos with models (cutting out the subject, erasing objects, editing by text) and
//! finding faces. Halden suggests models and downloads the ones the owner picks; it ships only a
//! small face model. Nothing here is advertised as "AI" in the apps: they are editing tools.

pub mod analysis;
pub mod bench;
pub mod catalog;
pub mod edit;
pub mod embed;
pub mod faces;
pub mod fake;
pub mod hardware;
pub mod looks;
pub mod ocr;
pub mod onnx;
pub mod prompt;
pub mod store;
pub mod tasks;

use self::catalog::Task;
use crate::config::AiConfig;

/// The model a task runs with: the one the owner picked, else the suggested one, else (for
/// editing by text) the first one installed. `None` when nothing suitable is installed.
pub fn model_for(config: &AiConfig, store: &store::Store, task: Task) -> Option<store::Installed> {
    if !config.enabled {
        return None;
    }
    let picked = match task {
        Task::Background => &config.background_model,
        Task::Erase => &config.erase_model,
        Task::Prompt => &config.prompt_model,
        Task::Faces => &config.faces_model,
        Task::Search => &config.search_model,
        Task::Text => &config.text_model,
    };
    let fits = |model: &store::Installed| model.task == task;
    if !picked.is_empty() {
        return store.get(picked).filter(fits);
    }
    if let Some(model) = catalog::default_for(task).and_then(|id| store.get(id)) {
        return Some(model);
    }
    store.installed().into_iter().find(fits)
}

/// Threads a model may use.
pub fn threads(config: &AiConfig) -> usize {
    let all = std::thread::available_parallelism().map_or(1, |n| n.get());
    match config.threads {
        0 => (all / 2).max(1),
        n => (n as usize).clamp(1, all),
    }
}
