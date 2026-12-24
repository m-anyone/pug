//! The release notes and both Linux binaries carry the same ordered source versions.

use std::{path::Path, time::Duration};

use anyhow::{Context, Result, ensure};
use semver::Version;
use tokio::{process::Command, time::timeout};

use super::{VERSION, require_enabled, stable};

const LIMIT: usize = 30;
const PREFIX: &str = "<!-- pug-upgrade-from:";

#[derive(Debug, thiserror::Error)]
#[error("Missing or invalid Pug upgrade compatibility list")]
pub struct InvalidSources;

#[derive(Debug, thiserror::Error)]
#[error(
    "Incompatible versions: Pug {current} -> {target}. Only the previous {LIMIT} stable releases can upgrade directly. Back up /opt/pug and run 'sudo pug update <version>' with a compatible intermediate release first."
)]
pub struct Incompatible {
    pub current: Version,
    pub target: Version,
}

// Keep the machine-readable header out of the notes displayed by the CLI and Web UI.
pub(super) fn split_notes(body: &str) -> (Option<&str>, &str) {
    let (first, notes) = body.split_once('\n').unwrap_or((body, ""));
    let Some(list) = first.trim_end_matches('\r').strip_prefix(PREFIX) else {
        return (None, body);
    };
    if notes.contains(PREFIX) {
        return (None, notes);
    }
    (
        list.strip_suffix(" -->"),
        notes.trim_start_matches(['\r', '\n']),
    )
}

pub(super) fn check(current: Version, target: Version, sources: &str) -> Result<()> {
    let mut previous = target.clone();
    let mut matched = false;
    // Check the entire descending list even if the first entry already matches.
    for (index, tag) in sources.split(',').enumerate() {
        let version = stable(tag).map_err(|_| InvalidSources)?;
        ensure!(index < LIMIT && version < previous, InvalidSources);
        matched |= version == current;
        previous = version;
    }
    ensure!(matched, Incompatible { current, target });
    Ok(())
}

// Run by the installed updater on the staged executable, before it opens any database.
pub fn check_upgrade_from(current: &str) -> Result<()> {
    require_enabled()?;
    let sources = option_env!("PUG_UPGRADE_FROM").context(InvalidSources)?;
    check(stable(current)?, stable(VERSION)?, sources)?;
    println!("{VERSION}\n{sources}");
    Ok(())
}

pub(super) async fn verify_candidate(
    path: &Path,
    current: &str,
    target: &str,
    sources: &str,
) -> Result<()> {
    let output = timeout(
        Duration::from_secs(10),
        Command::new(path)
            .args(["check-upgrade-from", current])
            .kill_on_drop(true)
            .output(),
    )
    .await
    .context("Pug upgrade compatibility check timed out")??;
    ensure!(
        output.status.success() && output.stdout == format!("{target}\n{sources}\n").as_bytes(),
        "Candidate Pug {target} failed the upgrade compatibility check for {current}"
    );
    Ok(())
}
