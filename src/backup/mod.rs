//! One online backup implementation for the CLI.
mod archive;
mod directory;
mod snapshot;
#[cfg(test)]
mod tests;

use crate::cli;
use anyhow::{Context, Result, ensure};
use directory::Directory;
use std::path::{Path, PathBuf};

struct Destination {
    directory: Directory,
    filename: String,
}

impl Destination {
    fn open(directory: &str) -> Result<Directory> {
        let directory = Directory::open(directory).map_err(anyhow::Error::msg)?;
        directory.writable().map_err(anyhow::Error::msg)?;
        Ok(directory)
    }

    fn new(directory: &str, filename: Option<&str>) -> Result<Self> {
        let filename = match filename {
            Some(name) => {
                ensure!(
                    !name.chars().any(char::is_control),
                    "Invalid backup filename"
                );
                name.to_owned()
            }
            None => {
                // Distinguish repeated runs even on the same second or after
                // the system clock is set back.
                let stamp = jiff::Timestamp::now()
                    .strftime("%Y%m%d-%H%M%SZ")
                    .to_string();
                format!("pug-{stamp}-{:08x}.tar.gz", rand::random::<u32>())
            }
        };
        Ok(Self {
            directory: Self::open(directory)?,
            filename,
        })
    }

    fn from_argument(path: &Path) -> Result<Self> {
        ensure!(!path.as_os_str().is_empty(), "Missing backup destination");
        let absolute = std::path::absolute(path)?;
        let path = absolute.to_str().context("Invalid backup path")?;
        if path.ends_with(".tar.gz") && !absolute.is_dir() {
            let parent = absolute.parent().context("Missing output directory")?;
            Self::new(
                parent.to_str().context("Invalid output directory")?,
                absolute.file_name().and_then(|name| name.to_str()),
            )
        } else {
            Self::new(path, None)
        }
    }
}

// The command dispatcher already holds the maintenance lock during the
// command and its audit entry.
pub(crate) async fn command(destination: &Path) -> Result<PathBuf> {
    create(
        Path::new(cli::ROOT),
        Destination::from_argument(destination)?,
    )
    .await
}

async fn create(root: &Path, destination: Destination) -> Result<PathBuf> {
    cli::check_root(root)?;
    ensure!(
        !root.join("data/reboot.json").try_exists()?,
        "请先执行 pug install 完成旧版重启计划迁移"
    );
    // Stage outside the live data directory. The archiver only sees the
    // checked portable files, never WALs, host databases or previous backups.
    let data = snapshot::capture(root).await?;
    archive::publish(data.path(), destination).await
}
