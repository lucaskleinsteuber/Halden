//! The models on this server: one folder per model under `[ai] models_dir`, with a
//! `halden-model.json` that is only written once every file is downloaded and checked. A model
//! without it is not installed (a download that broke off goes on where it stopped).

use std::{
    collections::HashMap,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result, bail};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::catalog::{self, Format, Role, Task};
use crate::db::now_ms;

const MANIFEST: &str = "halden-model.json";
/// Room left on the disk after a download, so the library never runs full because of a model.
const KEEP_FREE_BYTES: u64 = 2_000_000_000;
/// Tries per file before a download gives up (each goes on where the last one stopped).
const RETRIES: u32 = 8;

/// A downloaded file that is not what it should be; fetching it again won't help.
#[derive(Debug, thiserror::Error)]
#[error("{0}")]
struct Wrong(&'static str);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledFile {
    pub role: Role,
    pub name: String,
    pub sha256: String,
    pub bytes: u64,
}

/// What `halden-model.json` says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installed {
    pub id: String,
    pub task: Task,
    pub name: String,
    pub format: Format,
    pub files: Vec<InstalledFile>,
    /// Added by the owner, not from the catalogue.
    pub custom: bool,
    pub installed_at: i64,
}

impl Installed {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|file| file.bytes).sum()
    }

    /// The file with this role, if the model has one.
    pub fn file(&self, dir: &Path, role: Role) -> Option<PathBuf> {
        self.files
            .iter()
            .find(|file| file.role == role)
            .map(|file| dir.join(&self.id).join(&file.name))
    }
}

/// A file to fetch: where from, and the checksum it must have (empty for the owner's own
/// models: their checksum is recorded as downloaded).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wanted {
    pub role: Role,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub sha256: String,
    #[serde(default)]
    pub bytes: u64,
}

/// A model to install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub id: String,
    pub task: Task,
    pub name: String,
    pub format: Format,
    pub files: Vec<Wanted>,
    pub custom: bool,
}

impl Plan {
    pub fn from_catalog(model: &catalog::Model) -> Self {
        Self {
            id: model.id.to_owned(),
            task: model.task,
            name: model.name.to_owned(),
            format: model.format,
            files: model
                .files
                .iter()
                .map(|file| Wanted {
                    role: file.role,
                    name: file.name.to_owned(),
                    url: file.url.to_owned(),
                    sha256: file.sha256.to_owned(),
                    bytes: file.bytes,
                })
                .collect(),
            custom: false,
        }
    }

    /// The owner's own model: a name, what it is for, and where its files are.
    pub fn custom(
        task: Task,
        name: &str,
        format: Format,
        files: Vec<(Role, String)>,
    ) -> Result<Self> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 80 {
            bail!("give the model a name of at most 80 characters");
        }
        if files.is_empty() || files.len() > 8 {
            bail!("a model has between 1 and 8 files");
        }
        if !files.iter().any(|(role, _)| *role == Role::Main) {
            bail!("one of the files must be the model itself (role \"main\")");
        }
        let mut wanted = Vec::with_capacity(files.len());
        for (role, url) in files {
            let url = url.trim().to_owned();
            if !url.starts_with("https://") || url.len() > 2048 || url.contains(char::is_whitespace)
            {
                bail!("model files are fetched over https only: {url}");
            }
            let file_name = file_name_from_url(&url)
                .with_context(|| format!("can't tell the file's name from {url}"))?;
            if wanted.iter().any(|w: &Wanted| w.name == file_name) {
                bail!("{file_name} is given twice");
            }
            wanted.push(Wanted {
                role,
                name: file_name,
                url,
                sha256: String::new(),
                bytes: 0,
            });
        }
        Ok(Self {
            id: format!("custom-{}", slug(name)),
            task,
            name: name.to_owned(),
            format,
            files: wanted,
            custom: true,
        })
    }
}

/// The last part of a URL's path, made safe as a file name.
fn file_name_from_url(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let last = path.rsplit('/').next()?;
    let clean: String = last
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .collect();
    let clean = clean.trim_start_matches('.').to_owned();
    (!clean.is_empty() && clean != MANIFEST && clean.len() <= 200).then_some(clean)
}

fn slug(name: &str) -> String {
    let mut slug = String::new();
    for c in name.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    let slug: String = slug.chars().take(40).collect();
    if slug.is_empty() {
        "model".into()
    } else {
        slug
    }
}

/// A download that is running or broke off.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub done_bytes: u64,
    /// 0 while the size is not known yet (own models).
    pub total_bytes: u64,
    pub error: Option<String>,
}

/// How far a download is, and how to stop it while it runs.
type Download = (Progress, Option<tokio::task::AbortHandle>);

/// The models folder, and the downloads running into it.
#[derive(Clone)]
pub struct Store {
    dir: PathBuf,
    downloads: Arc<Mutex<HashMap<String, Download>>>,
}

impl Store {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            downloads: Arc::default(),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Every installed model.
    pub fn installed(&self) -> Vec<Installed> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut all: Vec<Installed> = entries
            .flatten()
            .filter_map(|entry| read_manifest(&entry.path()))
            .collect();
        all.sort_by(|a, b| a.id.cmp(&b.id));
        all
    }

    pub fn get(&self, id: &str) -> Option<Installed> {
        valid_id(id).then(|| read_manifest(&self.dir.join(id)))?
    }

    /// Downloads in progress or broken off, by model.
    pub fn progress(&self) -> HashMap<String, Progress> {
        self.downloads
            .lock()
            .map(|map| {
                map.iter()
                    .map(|(id, (p, _))| (id.clone(), p.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Starts fetching a model in the background (nothing happens if it is already coming).
    pub fn start(&self, plan: Plan) -> Result<()> {
        if !valid_id(&plan.id) {
            bail!("not a model id: {}", plan.id);
        }
        if self.get(&plan.id).is_some() {
            bail!("{} is installed already", plan.name);
        }
        let mut downloads = self
            .downloads
            .lock()
            .map_err(|_| anyhow::anyhow!("poisoned"))?;
        if let Some((progress, Some(_))) = downloads.get(&plan.id)
            && progress.error.is_none()
        {
            return Ok(());
        }
        let total = plan.files.iter().map(|f| f.bytes).sum();
        let store = self.clone();
        let id = plan.id.clone();
        let task = tokio::spawn(async move {
            let result = store.download(&plan).await;
            let mut downloads = match store.downloads.lock() {
                Ok(map) => map,
                Err(_) => return,
            };
            match result {
                Ok(()) => {
                    downloads.remove(&plan.id);
                    tracing::info!(model = %plan.id, "model installed");
                }
                Err(error) => {
                    tracing::warn!(model = %plan.id, %error, "a model download failed");
                    if let Some((progress, handle)) = downloads.get_mut(&plan.id) {
                        progress.error = Some(format!("{error:#}"));
                        *handle = None;
                    }
                }
            }
        });
        downloads.insert(
            id,
            (
                Progress {
                    done_bytes: 0,
                    total_bytes: total,
                    error: None,
                },
                Some(task.abort_handle()),
            ),
        );
        Ok(())
    }

    /// Stops a download (what came already stays, so starting again goes on from there).
    pub fn cancel(&self, id: &str) {
        if let Ok(mut downloads) = self.downloads.lock()
            && let Some((_, Some(handle))) = downloads.remove(id)
        {
            handle.abort();
        }
    }

    /// Removes a model and everything downloaded for it.
    pub fn remove(&self, id: &str) -> Result<bool> {
        if !valid_id(id) {
            return Ok(false);
        }
        self.cancel(id);
        let folder = self.dir.join(id);
        match std::fs::remove_dir_all(&folder) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => {
                Err(error).with_context(|| format!("could not remove {}", folder.display()))
            }
        }
    }

    /// Bytes the models take on the disk (finished or not).
    /// Folders of models this version no longer runs (e.g. those for editing photos): Halden
    /// leaves them for the owner to delete.
    pub fn leftovers(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter(|e| e.path().join(MANIFEST).is_file() && read_manifest(&e.path()).is_none())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        names.sort();
        names
    }

    pub fn used_bytes(&self) -> u64 {
        fn walk(path: &Path) -> u64 {
            let Ok(entries) = std::fs::read_dir(path) else {
                return 0;
            };
            entries
                .flatten()
                .map(|entry| match entry.metadata() {
                    Ok(meta) if meta.is_dir() => walk(&entry.path()),
                    Ok(meta) => meta.len(),
                    Err(_) => 0,
                })
                .sum()
        }
        walk(&self.dir)
    }

    fn set_done(&self, id: &str, done: u64, total: u64) {
        if let Ok(mut downloads) = self.downloads.lock()
            && let Some((progress, _)) = downloads.get_mut(id)
        {
            progress.done_bytes = done;
            if total > 0 {
                progress.total_bytes = total;
            }
        }
    }

    async fn download(&self, plan: &Plan) -> Result<()> {
        let folder = self.dir.join(&plan.id);
        crate::fsutil::create_dir(&self.dir, 0o750)?;
        crate::fsutil::create_dir(&folder, 0o750)?;
        let needed: u64 = plan.files.iter().map(|f| f.bytes).sum();
        if let Ok(free) = fs4::available_space(&self.dir)
            && needed > 0
            && free < needed.saturating_add(KEEP_FREE_BYTES)
        {
            bail!(
                "not enough room: the model needs {:.1} GB and {:.1} GB are free",
                needed as f64 / 1e9,
                free as f64 / 1e9
            );
        }
        let client = crate::update::client()?;
        let mut files = Vec::with_capacity(plan.files.len());
        let mut before = 0u64;
        for wanted in &plan.files {
            // Connections to the model hosts stall now and then: try again, going on from where
            // it stopped, before giving up. A file that is wrong is not fetched again.
            let mut attempt = 0;
            let (sha256, bytes) = loop {
                match self
                    .fetch(&client, &plan.id, &folder, wanted, before, needed)
                    .await
                {
                    Ok(done) => break done,
                    Err(error)
                        if attempt + 1 < RETRIES && error.downcast_ref::<Wrong>().is_none() =>
                    {
                        attempt += 1;
                        tracing::info!(model = %plan.id, file = %wanted.name, attempt, %error,
                            "a model download stalled; going on");
                        tokio::time::sleep(std::time::Duration::from_secs(5 * attempt as u64))
                            .await;
                    }
                    Err(error) => {
                        return Err(error)
                            .with_context(|| format!("{} could not be downloaded", wanted.name));
                    }
                }
            };
            before += bytes;
            files.push(InstalledFile {
                role: wanted.role,
                name: wanted.name.clone(),
                sha256,
                bytes,
            });
        }
        let installed = Installed {
            id: plan.id.clone(),
            task: plan.task,
            name: plan.name.clone(),
            format: plan.format,
            files,
            custom: plan.custom,
            installed_at: now_ms(),
        };
        let json = serde_json::to_vec_pretty(&installed)?;
        crate::fsutil::write_atomic(&folder.join(MANIFEST), &json, 0o640)?;
        Ok(())
    }

    /// Fetches one file into the model's folder, going on from a `.part` left by an earlier try,
    /// and checks it. Returns its checksum and size.
    async fn fetch(
        &self,
        client: &reqwest::Client,
        id: &str,
        folder: &Path,
        wanted: &Wanted,
        before: u64,
        total: u64,
    ) -> Result<(String, u64)> {
        let target = folder.join(&wanted.name);
        // Finished in an earlier try: only check it again.
        if let Ok(meta) = std::fs::metadata(&target)
            && (wanted.bytes == 0 || meta.len() == wanted.bytes)
        {
            let sha = hash_file(target.clone()).await?;
            if wanted.sha256.is_empty() || sha.eq_ignore_ascii_case(&wanted.sha256) {
                self.set_done(id, before + meta.len(), total);
                return Ok((sha, meta.len()));
            }
            std::fs::remove_file(&target)?;
        }
        let part = folder.join(format!("{}.part", wanted.name));
        let mut hasher = Sha256::new();
        let mut have = match std::fs::metadata(&part) {
            Ok(meta) => meta.len(),
            Err(_) => 0,
        };
        if have > 0 {
            // Hash what is there, so the checksum covers the whole file.
            let (h, n) = hash_prefix(part.clone(), have).await?;
            hasher = h;
            have = n;
        }
        let mut request = client.get(&wanted.url);
        if have > 0 {
            request = request.header("range", format!("bytes={have}-"));
        }
        let response = request.send().await?.error_for_status()?;
        let resumed = response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
        if have > 0 && !resumed {
            // The server sent everything again.
            hasher = Sha256::new();
            have = 0;
        }
        let expected = if wanted.bytes > 0 {
            wanted.bytes
        } else {
            response.content_length().map_or(0, |len| len + have)
        };
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(resumed)
            .truncate(!resumed)
            .open(&part)?;
        let mut stream = response.bytes_stream();
        let mut last_report = 0u64;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("the download broke off")?;
            have += chunk.len() as u64;
            if expected > 0 && have > expected {
                let _ = std::fs::remove_file(&part);
                return Err(Wrong("the file is bigger than expected").into());
            }
            hasher.update(&chunk);
            file.write_all(&chunk)?;
            if have - last_report > 8 * 1024 * 1024 {
                last_report = have;
                self.set_done(id, before + have, total.max(before + expected));
            }
        }
        file.sync_all()?;
        drop(file);
        if expected > 0 && have != expected {
            bail!("the download is incomplete ({have} of {expected} bytes)");
        }
        let sha = hex::encode(hasher.finalize());
        if !wanted.sha256.is_empty() && !sha.eq_ignore_ascii_case(&wanted.sha256) {
            let _ = std::fs::remove_file(&part);
            return Err(Wrong("the file doesn't match its checksum; it was thrown away").into());
        }
        std::fs::rename(&part, &target)?;
        self.set_done(id, before + have, total.max(before + have));
        Ok((sha, have))
    }
}

/// Folder names are model ids: lower-case letters, digits, `-`, `_` and `.`, no leading dot.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && !id.starts_with('.')
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'))
}

fn read_manifest(folder: &Path) -> Option<Installed> {
    let text = std::fs::read(folder.join(MANIFEST)).ok()?;
    let installed: Installed = serde_json::from_slice(&text).ok()?;
    // The folder decides the id; a manifest that says otherwise was copied by hand.
    (folder.file_name()?.to_str()? == installed.id && valid_id(&installed.id)).then_some(installed)
}

async fn hash_file(path: PathBuf) -> Result<String> {
    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(&path)?;
        let (hasher, _) = feed(file, u64::MAX)?;
        Ok(hex::encode(hasher.finalize()))
    })
    .await?
}

async fn hash_prefix(path: PathBuf, len: u64) -> Result<(Sha256, u64)> {
    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(&path)?;
        feed(file, len)
    })
    .await?
}

/// Hashes up to `len` bytes of `file`.
fn feed(file: std::fs::File, len: u64) -> Result<(Sha256, u64)> {
    use std::io::Read;
    let mut reader = file.take(len);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            return Ok((hasher, total));
        }
        hasher.update(&buffer[..n]);
        total += n as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_urls_are_safe() {
        assert_eq!(
            file_name_from_url("https://huggingface.co/a/b/resolve/main/x/model.onnx?download=1"),
            Some("model.onnx".into())
        );
        assert_eq!(file_name_from_url("https://x.org/../..").as_deref(), None);
        assert_eq!(
            file_name_from_url("https://x.org/a/.hidden").as_deref(),
            Some("hidden")
        );
        assert_eq!(file_name_from_url("https://x.org/a/").as_deref(), None);
        assert_eq!(
            file_name_from_url(&format!("https://x.org/{MANIFEST}")),
            None
        );
    }

    #[test]
    fn own_models_are_checked() {
        let plan = Plan::custom(
            Task::Faces,
            "My Faces 2",
            Format::Onnx,
            vec![(Role::Main, "https://example.org/m/cut.onnx".into())],
        )
        .unwrap();
        assert_eq!(plan.id, "custom-my-faces-2");
        assert!(plan.custom);
        assert!(valid_id(&plan.id));

        let http = Plan::custom(
            Task::Faces,
            "x",
            Format::Onnx,
            vec![(Role::Main, "http://example.org/a.onnx".into())],
        );
        assert!(http.is_err());
        let no_main = Plan::custom(
            Task::Faces,
            "x",
            Format::Onnx,
            vec![(Role::Second, "https://example.org/a.onnx".into())],
        );
        assert!(no_main.is_err());
        assert!(Plan::custom(Task::Faces, " ", Format::Onnx, vec![]).is_err());
    }

    #[test]
    fn ids_cannot_leave_the_folder() {
        assert!(valid_id("own"));
        assert!(valid_id("qwen-image-edit-q4"));
        assert!(!valid_id(".."));
        assert!(!valid_id("a/b"));
        assert!(!valid_id("A"));
        assert!(!valid_id(""));
    }

    #[test]
    fn a_manifest_only_counts_in_its_own_folder() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        let installed = Installed {
            id: "own".into(),
            task: Task::Faces,
            name: "Own".into(),
            format: Format::Onnx,
            files: vec![],
            custom: false,
            installed_at: 1,
        };
        std::fs::create_dir_all(dir.path().join("own")).unwrap();
        std::fs::create_dir_all(dir.path().join("other")).unwrap();
        let json = serde_json::to_vec(&installed).unwrap();
        std::fs::write(dir.path().join("own").join(MANIFEST), &json).unwrap();
        std::fs::write(dir.path().join("other").join(MANIFEST), &json).unwrap();
        assert_eq!(store.installed(), vec![installed.clone()]);
        assert_eq!(store.get("own"), Some(installed));
        assert!(store.get("other").is_none());
        assert!(store.remove("own").unwrap());
        assert!(store.installed().is_empty());
    }

    #[test]
    fn models_for_editing_are_left_over() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(dir.path().to_path_buf());
        std::fs::create_dir_all(dir.path().join("lama")).unwrap();
        std::fs::write(
            dir.path().join("lama").join(MANIFEST),
            r#"{"id":"lama","task":"erase","name":"LaMa","format":"onnx","files":[],"custom":false,"installedAt":1}"#,
        )
        .unwrap();
        assert!(store.installed().is_empty());
        assert_eq!(store.leftovers(), ["lama"]);
    }
}
