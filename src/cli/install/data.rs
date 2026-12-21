//! Portable state is identified by the configuration and account database.
//! The installation marker belongs to the host, never to a new data volume.
use super::paths;
use anyhow::{Result, ensure};
use std::{fs, path::Path};

pub fn check_root(root: &Path) -> Result<()> {
    paths::check_dir(root)?;
    paths::check_file(&root.join("config.toml"))?;
    let data = root.join("data");
    paths::check_dir(&data)?;
    paths::check_file(&data.join("pug.db"))?;
    for name in ["pug.db-wal", "pug.db-shm", "pug.db-journal", "reboot.json"] {
        let path = data.join(name);
        if paths::exists(&path)? {
            paths::check_file(&path)?;
        }
    }
    Ok(())
}

pub fn fresh(root: &Path) -> Result<bool> {
    if !paths::exists(root)? {
        return Ok(true);
    }
    paths::check_dir(root)?;
    // An empty directory (including an empty mounted volume) is a first install.
    // An incomplete backup must never generate a replacement administrator.
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if entry.file_name() != "lost+found" || !entry.file_type()?.is_dir() {
            check_root(root)?;
            return Ok(false);
        }
    }
    Ok(true)
}

pub fn legacy(root: &Path) -> Result<bool> {
    if !paths::marked(root)? {
        return Ok(false);
    }
    for name in ["pug", ".maintenance.lock"] {
        let path = root.join(name);
        if paths::exists(&path)? {
            paths::check_file(&path)?;
        }
    }
    for name in ["backup", "cache"] {
        let path = root.join(name);
        if paths::exists(&path)? {
            paths::check_dir(&path)?;
        }
    }
    Ok(true)
}

// Clean up an old installation only after the new service and timers are ready.
// Its binary and rollback point may be for a different architecture.
pub fn retire_legacy(root: &Path) -> Result<()> {
    ensure!(legacy(root)?, "Missing legacy installation marker");
    for name in [
        "pug",
        ".maintenance.lock",
        "backup/pug",
        "backup/previous.json",
    ] {
        let path = root.join(name);
        if paths::exists(&path)? {
            paths::check_file(&path)?;
            fs::remove_file(path)?;
        }
    }
    for name in ["cache", "backup"] {
        let dir = root.join(name);
        if paths::exists(&dir)? {
            paths::remove_empty(&dir)?;
        }
    }
    fs::remove_file(root.join(paths::MARKER))?;
    Ok(())
}

#[cfg(test)]
mod tests;
