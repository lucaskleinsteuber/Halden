//! `halden duplicates`: search for duplicates now, without waiting for the daily search.

use std::path::Path;

use anyhow::{Result, bail};
use clap::Subcommand;

use super::with_database;
use crate::library::duplicates::store;

#[derive(Subcommand)]
pub enum DuplicatesCommand {
    /// Look for copies among all photos again (the running server does it, at low priority;
    /// nothing is merged by itself)
    Scan,
}

pub async fn run(config_path: &Path, command: DuplicatesCommand) -> Result<()> {
    with_database(config_path, async |config, db| {
        let DuplicatesCommand::Scan = command;
        if !config.library.find_duplicates {
            bail!("finding duplicates is turned off (library.find_duplicates)");
        }
        let photos = store::request_scan(db).await?;
        println!(
            "The server now looks for copies among {photos} photos, in the background. What it \
             finds shows in the app under Albums › Duplicates."
        );
        Ok(())
    })
    .await
}
