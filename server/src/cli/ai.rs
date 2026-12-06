//! `halden ai`: the models for photo editing and face finding.

use std::{os::unix::fs::MetadataExt, path::Path, time::Duration};

use anyhow::{Context, Result, bail};
use clap::{Subcommand, ValueEnum};

use crate::{
    ai::{
        self,
        catalog::{self, Format, Role, Task},
        hardware::{Fit, Hardware},
        store::{Plan, Store},
    },
    config::{
        Config,
        edit::{self, Change},
        keys,
    },
};

#[derive(Subcommand)]
pub enum AiCommand {
    /// Show this machine's hardware, the suggested models and what is installed.
    Status,
    /// Download a suggested model (see `halden ai status`).
    Install { id: String },
    /// Add a model of your own by its download addresses (https), e.g. from Hugging Face.
    Add {
        /// What it is for
        #[arg(long, value_enum)]
        task: TaskArg,
        /// A name for it
        #[arg(long)]
        name: String,
        /// onnx or gguf
        #[arg(long, value_enum)]
        format: FormatArg,
        /// The model file
        #[arg(long)]
        url: String,
        /// More files, as role=url (roles: second, text-encoder, vision, decoder, lora, tokenizer, dictionary)
        #[arg(long = "file")]
        files: Vec<String>,
    },
    /// Use this model for its task (the server picks it up by itself).
    Use { id: String },
    /// Remove a model and its files.
    Remove { id: String },
    /// Measure how fast ONNX model files run here (made-up inputs of the right size).
    Bench {
        /// ONNX files to measure
        files: Vec<std::path::PathBuf>,
        /// Timed runs after the first
        #[arg(long, default_value_t = 10)]
        runs: usize,
        /// Threads (0: what the server would use)
        #[arg(long, default_value_t = 0)]
        threads: usize,
        /// Fixed input sizes, as name=1x3x256x256 (open sizes are filled in otherwise)
        #[arg(long = "shape")]
        shapes: Vec<ai::bench::ShapeOverride>,
        /// Also time a search over this many stored vectors, as countxdims (e.g. 50000x768)
        #[arg(long)]
        search: Option<String>,
        /// Save each model in ONNX Runtime's own format first and run it from those bytes
        #[arg(long)]
        ort_format: bool,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum TaskArg {
    Background,
    Erase,
    Prompt,
    Faces,
    Search,
    Text,
}

impl From<TaskArg> for Task {
    fn from(task: TaskArg) -> Self {
        match task {
            TaskArg::Background => Task::Background,
            TaskArg::Erase => Task::Erase,
            TaskArg::Prompt => Task::Prompt,
            TaskArg::Faces => Task::Faces,
            TaskArg::Search => Task::Search,
            TaskArg::Text => Task::Text,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum FormatArg {
    Onnx,
    Gguf,
}

fn role(text: &str) -> Result<Role> {
    Ok(match text {
        "main" => Role::Main,
        "second" => Role::Second,
        "text-encoder" => Role::TextEncoder,
        "vision" => Role::Vision,
        "decoder" => Role::Decoder,
        "lora" => Role::Lora,
        "tokenizer" => Role::Tokenizer,
        "dictionary" => Role::Dictionary,
        _ => bail!("unknown role {text}"),
    })
}

fn gb(bytes: u64) -> String {
    if bytes < 1_000_000_000 {
        format!("{} MB", bytes.div_ceil(1_000_000))
    } else {
        format!("{:.1} GB", bytes as f64 / 1e9)
    }
}

/// How far each account's photos are searchable (when the database can be opened).
async fn searchable(config: &Config, store: &Store) {
    let model = ai::analysis::search_model(&config.ai, store);
    let text = ai::analysis::text_model(&config.ai, store);
    if model.is_none() && text.is_none() {
        return;
    }
    let Ok(database) = super::Database::open(config).await else {
        return;
    };
    if let Ok(users) = crate::accounts::list_users(database.pool()).await {
        for user in users {
            if let Ok(progress) = ai::analysis::progress(
                database.pool(),
                &user.user.id,
                model.as_deref(),
                text.as_deref(),
            )
            .await
            {
                println!(
                    "{:<11} {} of {} photos searchable, text read in {}",
                    user.user.username, progress.searchable, progress.total, progress.text_done
                );
            }
        }
    }
    let _ = database.close().await;
}

pub async fn run(config_path: &Path, command: AiCommand) -> Result<()> {
    let config = Config::load(config_path)?;
    let store = Store::new(config.models_dir());
    match command {
        AiCommand::Status => {
            let hardware = Hardware::detect();
            println!(
                "Hardware: {} memory, {} threads, {}",
                gb(hardware.memory_bytes),
                hardware.cpu_threads,
                hardware
                    .gpu
                    .as_ref()
                    .map_or("no graphics card".to_owned(), |gpu| format!(
                        "{} ({})",
                        gpu.name,
                        gb(gpu.memory_bytes)
                    ))
            );
            println!(
                "ONNX Runtime: {}",
                crate::ai::onnx::library_path().map_or(
                    "not found (editing with the small models won't work)".to_owned(),
                    |p| p.display().to_string()
                )
            );
            println!(
                "Models: {} ({} used){}\n",
                store.dir().display(),
                gb(store.used_bytes()),
                if config.ai.enabled {
                    ""
                } else {
                    ", turned off (ai.enabled)"
                }
            );
            for task in Task::ALL {
                let using = ai::model_for(&config.ai, &store, task)
                    .map_or("nothing installed".to_owned(), |m| m.name);
                println!("{:<11} uses {using}", task.as_str());
            }
            searchable(&config, &store).await;
            println!("\nSuggested:");
            let installed = store.installed();
            for model in catalog::MODELS {
                let state = if installed.iter().any(|i| i.id == model.id) {
                    "installed"
                } else {
                    match hardware.fit(model) {
                        Fit::Good => "fits",
                        Fit::Slow => "slow here",
                        Fit::TooBig => "too big here",
                        Fit::TooSlow => "too slow here",
                    }
                };
                println!(
                    "  {:<26} {:<11} {:>8}  {:<13} {}{}",
                    model.id,
                    model.task.as_str(),
                    gb(model.bytes()),
                    state,
                    model.license,
                    if model.commercial_use {
                        ""
                    } else {
                        " (not for commercial use)"
                    }
                );
            }
            let own: Vec<_> = installed.into_iter().filter(|i| i.custom).collect();
            if !own.is_empty() {
                println!("\nYour own:");
                for model in own {
                    println!(
                        "  {:<26} {:<11} {:>8}  {}",
                        model.id,
                        model.task.as_str(),
                        gb(model.bytes()),
                        model.name
                    );
                }
            }
        }
        AiCommand::Install { id } => {
            let model = catalog::find(&id)
                .with_context(|| format!("{id} is not a suggested model (see halden ai status)"))?;
            if Hardware::detect().fit(model) == Fit::TooBig {
                println!(
                    "Warning: {} needs more memory than this machine has.",
                    model.name
                );
            }
            fetch(&store, Plan::from_catalog(model)).await?;
        }
        AiCommand::Add {
            task,
            name,
            format,
            url,
            files,
        } => {
            let mut all = vec![(Role::Main, url)];
            for file in files {
                let (r, u) = file
                    .split_once('=')
                    .with_context(|| format!("{file}: give it as role=url"))?;
                all.push((role(r)?, u.to_owned()));
            }
            let format = match format {
                FormatArg::Onnx => Format::Onnx,
                FormatArg::Gguf => Format::Gguf,
            };
            let plan = Plan::custom(task.into(), &name, format, all)?;
            let id = plan.id.clone();
            fetch(&store, plan).await?;
            println!("Use it with: sudo halden ai use {id}");
        }
        AiCommand::Use { id } => {
            let model = store
                .get(&id)
                .with_context(|| format!("{id} is not installed"))?;
            let key = keys::find(&format!("ai.{}_model", model.task.as_str()))
                .expect("every task has a model setting");
            edit::change(config_path, &[(key, Change::Set(id.clone().into()))])?;
            println!("{} now uses {}.", model.task.as_str(), model.name);
        }
        AiCommand::Remove { id } => {
            if store.remove(&id)? {
                println!("{id} is removed.");
            } else {
                bail!("{id} is not installed");
            }
        }
        AiCommand::Bench {
            files,
            runs,
            threads,
            shapes,
            search,
            ort_format,
        } => bench(
            &config,
            &files,
            runs,
            threads,
            &shapes,
            search.as_deref(),
            ort_format,
        )?,
    }
    Ok(())
}

fn bench(
    config: &Config,
    files: &[std::path::PathBuf],
    runs: usize,
    threads: usize,
    shapes: &[ai::bench::ShapeOverride],
    search: Option<&str>,
    ort_format: bool,
) -> Result<()> {
    let threads = if threads == 0 {
        ai::threads(&config.ai)
    } else {
        threads
    };
    let hardware = Hardware::detect();
    println!(
        "{} threads used of {}, {} memory, processor: {}",
        threads,
        hardware.cpu_threads,
        gb(hardware.memory_bytes),
        hardware.cpu_features.join(" ")
    );
    let sessions = ai::onnx::Sessions::default();
    for file in files {
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        let report = if ort_format {
            let (convert, report) =
                ai::bench::bench_ort_format(&sessions, file, threads, runs, shapes)?;
            println!(
                "\n{} (saved in ONNX Runtime's format in {:.0} ms)",
                file.display(),
                ms(convert)
            );
            report
        } else {
            println!("\n{}", file.display());
            ai::bench::bench(&sessions, file, threads, runs, shapes)?
        };
        for (name, dims) in &report.inputs {
            let dims: Vec<String> = dims.iter().map(ToString::to_string).collect();
            println!("  input {name}: {}", dims.join("x"));
        }
        println!(
            "  load {:.0} ms, first run {:.0} ms, median {:.0} ms (fastest {:.0}, slowest {:.0}) over {} runs",
            ms(report.load),
            ms(report.first),
            ms(report.median()),
            report.runs.first().map_or(0.0, |d| ms(*d)),
            report.runs.last().map_or(0.0, |d| ms(*d)),
            report.runs.len()
        );
        if let Some(bytes) = report.peak_memory_bytes {
            println!("  memory so far: {}", gb(bytes));
        }
        sessions.clear();
    }
    if let Some(search) = search {
        let (count, dims) = search
            .split_once('x')
            .and_then(|(c, d)| Some((c.parse::<usize>().ok()?, d.parse::<usize>().ok()?)))
            .context("give the search size as countxdims, e.g. 50000x768")?;
        let mut times: Vec<Duration> = (0..5).map(|_| ai::bench::search(count, dims)).collect();
        times.sort();
        println!(
            "\nsearch over {count} vectors of {dims}: {:.1} ms (median of 5)",
            times[2].as_secs_f64() * 1000.0
        );
    }
    Ok(())
}

/// Downloads a model here and now, showing how far it is, and hands it to the server's user.
async fn fetch(store: &Store, plan: Plan) -> Result<()> {
    let id = plan.id.clone();
    let name = plan.name.clone();
    store.start(plan)?;
    println!("Downloading {name} …");
    let mut last = String::new();
    loop {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let progress = store.progress().remove(&id);
        match progress {
            None => break,
            Some(p) if p.error.is_some() => {
                bail!("{}", p.error.unwrap_or_default());
            }
            Some(p) => {
                let line = if p.total_bytes > 0 {
                    format!("{} of {}", gb(p.done_bytes), gb(p.total_bytes))
                } else {
                    gb(p.done_bytes)
                };
                if line != last {
                    println!("  {line}");
                    last = line;
                }
            }
        }
    }
    if store.get(&id).is_none() {
        bail!("the download stopped; run the same command again to go on");
    }
    // Run as root: the files belong to whoever owns the data folder (the server's user).
    if let Ok(meta) = std::fs::metadata(store.dir().parent().unwrap_or(store.dir())) {
        let _ = chown_tree(store.dir(), meta.uid(), meta.gid());
    }
    println!("{name} is installed.");
    Ok(())
}

fn chown_tree(path: &Path, uid: u32, gid: u32) -> std::io::Result<()> {
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Ok(());
    }
    std::os::unix::fs::chown(path, Some(uid), Some(gid))?;
    if meta.is_dir() {
        for entry in std::fs::read_dir(path)? {
            chown_tree(&entry?.path(), uid, gid)?;
        }
    }
    Ok(())
}
