//! `halden search`: search an account's photos from the terminal, the way the apps do (for
//! trying search models and checking what the server found in the photos).

use std::path::Path;

use anyhow::{Context, Result, bail};
use clap::Args;

use super::with_database;
use crate::{
    ai::{analysis, onnx::Sessions, store::Store},
    library::search::{self, Index, Query},
};

#[derive(Args)]
pub struct SearchArgs {
    /// What to look for, in plain English; words in "quotes" only in the text of the photos
    pub query: String,
    /// Whose photos (user name)
    #[arg(long)]
    pub user: String,
    /// At most this many results
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

pub async fn run(config_path: &Path, args: SearchArgs) -> Result<()> {
    with_database(config_path, async |config, db| {
        let user = crate::accounts::user_by_name(db, &args.user)
            .await?
            .with_context(|| format!("there is no account {:?}", args.user))?;
        let query = Query {
            q: args.query.clone(),
            limit: Some(args.limit.clamp(1, search::MAX_RESULTS)),
            ..Query::default()
        };
        if let Err(problem) = query.check() {
            bail!("{problem}");
        }
        let store = Store::new(config.models_dir());
        let model = analysis::search_model(&config.ai, &store);
        let text_model = analysis::text_model(&config.ai, &store);
        let progress =
            analysis::progress(db, &user.id, model.as_deref(), text_model.as_deref()).await?;
        println!(
            "{} of {} photos searchable ({}), text read in {} ({})\n",
            progress.searchable,
            progress.total,
            model.as_deref().unwrap_or("no search model"),
            progress.text_done,
            text_model.as_deref().unwrap_or("text reading off"),
        );
        let started = std::time::Instant::now();
        let vector = match query.words() {
            Some(words) => {
                let (ai, store) = (config.ai.clone(), store.clone());
                tokio::task::spawn_blocking(move || {
                    analysis::embed_words(&ai, &store, &Sessions::default(), &words)
                })
                .await??
            }
            None => None,
        };
        let vector = vector
            .as_ref()
            .map(|(model, v)| (model.as_str(), v.as_slice(), analysis::min_score(model)));
        let found = search::run(db, &Index::default(), &user.id, &query, vector).await?;
        if !found.understood {
            println!("(no search model: looked for the words in the text of the photos only)");
        }
        for hit in &found.results {
            let row: Option<(Option<i64>, Option<String>)> =
                sqlx::query_as("SELECT taken_at, title FROM assets WHERE id = ?")
                    .bind(&hit.id)
                    .fetch_optional(db.read())
                    .await?;
            let (taken, title) = row.unwrap_or_default();
            let when = taken
                .and_then(chrono::DateTime::from_timestamp_millis)
                .map_or("unknown date".to_owned(), |t| {
                    t.format("%d.%m.%Y").to_string()
                });
            let about = hit.text.as_deref().or(title.as_deref()).unwrap_or("");
            println!("{}  {when:<12}  {about}", hit.id);
        }
        println!(
            "\n{} found in {} ms",
            found.results.len(),
            started.elapsed().as_millis()
        );
        Ok(())
    })
    .await
}
