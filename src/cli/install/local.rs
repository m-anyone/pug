//! Host-local databases belong to root, separate from the dynamic script user.
use super::paths;
use anyhow::{Result, ensure};
use std::{
    fs,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
};

pub(super) const DIR: &str = "/var/lib/pug";
const DATABASES: [&str; 1] = ["task-runs.db"];

fn files(dir: &Path) -> impl Iterator<Item = PathBuf> {
    DATABASES.into_iter().flat_map(move |name| {
        ["-shm", "-wal", "-journal", ""]
            .into_iter()
            .map(move |suffix| dir.join(format!("{name}{suffix}")))
    })
}

fn managed(dir: &Path) -> Result<bool> {
    if !paths::exists(dir)? {
        return Ok(false);
    }
    paths::check_dir(dir)?;
    if !paths::marked(dir)? {
        ensure!(
            fs::read_dir(dir)?.next().is_none(),
            "Unmanaged directory: {}",
            dir.display()
        );
        return Ok(false);
    }
    // Validate the database and its sidecars before changing any file.
    for file in files(dir) {
        if paths::exists(&file)? {
            paths::check_file(&file)?;
            ensure!(
                file.symlink_metadata()?.nlink() == 1,
                "Linked local database file: {}",
                file.display()
            );
        }
    }
    Ok(true)
}

pub(crate) fn prepare() -> Result<PathBuf> {
    prepare_in(Path::new(DIR))
}

fn prepare_in(dir: &Path) -> Result<PathBuf> {
    let owned = managed(dir)?;
    paths::private_dir(dir)?;
    if !owned {
        paths::create(&dir.join(paths::MARKER), b"Pug\n", 0o600)?;
    }
    let [history] = DATABASES.map(|name| dir.join(name));
    for file in files(dir) {
        if paths::exists(&file)? {
            fs::set_permissions(file, fs::Permissions::from_mode(0o600))?;
        } else if file == history {
            paths::create(&file, &[], 0o600)?;
        }
    }
    Ok(history)
}

pub(super) fn purge() -> Result<()> {
    clear(Path::new(DIR))
}

fn clear(dir: &Path) -> Result<()> {
    if managed(dir)? {
        // Remove only Pug's SQLite files, including any sidecars left by a crash.
        for path in files(dir) {
            if paths::exists(&path)? {
                fs::remove_file(path)?;
            }
        }
        fs::remove_file(dir.join(paths::MARKER))?;
        paths::remove_empty(dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn prepare_keeps_existing_data_and_protects_the_local_database() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("pug");
        let history = prepare_in(&dir)?;
        assert_eq!(history, dir.join("task-runs.db"));
        assert_eq!(dir.metadata()?.mode() & 0o777, 0o700);
        assert_eq!(history.metadata()?.mode() & 0o777, 0o600);
        assert_eq!(fs::read_dir(&dir)?.count(), 2); // marker and history
        fs::write(&history, b"runs")?;
        prepare_in(&dir)?;
        assert_eq!(fs::read(&history)?, b"runs");
        for file in files(&dir) {
            fs::write(&file, b"keep")?;
            fs::set_permissions(file, fs::Permissions::from_mode(0o644))?;
        }
        prepare_in(&dir)?;
        for file in files(&dir) {
            assert_eq!(file.metadata()?.mode() & 0o777, 0o600);
            assert_eq!(fs::read(file)?, b"keep");
        }
        clear(&dir)?;
        assert!(!dir.exists());
        prepare_in(&dir)?;
        assert_eq!(fs::read(history)?, b"");
        Ok(())
    }

    #[test]
    fn prepare_and_purge_reject_unmanaged_or_linked_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dir = root.path().join("pug");
        fs::create_dir(&dir)?;
        fs::write(dir.join("task-runs.db"), b"unrelated")?;
        assert!(clear(&dir).is_err());
        fs::write(dir.join(paths::MARKER), b"Pug\n")?;
        for name in [
            "task-runs.db-wal",
            "task-runs.db-shm",
            "task-runs.db-journal",
        ] {
            let link = dir.join(name);
            symlink(root.path().join("missing"), &link)?;
            assert!(prepare_in(&dir).is_err());
            assert!(clear(&dir).is_err());
            fs::remove_file(link)?;
        }
        let outside = root.path().join("outside");
        fs::write(&outside, b"private")?;
        fs::hard_link(&outside, dir.join("task-runs.db-shm"))?;
        assert!(prepare_in(&dir).is_err());
        assert!(clear(&dir).is_err());
        assert_eq!(fs::read(dir.join("task-runs.db"))?, b"unrelated");
        assert_eq!(fs::read(outside)?, b"private");
        Ok(())
    }
}
