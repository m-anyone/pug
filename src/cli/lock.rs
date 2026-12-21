use std::{fs::File, os::unix::fs::OpenOptionsExt, path::Path};

use anyhow::{Context, Result};

const LAUNCH: &str = "/run/pug-task-launch.lock";

/// Keep a stable inode across purge and reinstall. Dropping the file releases
/// the OS lock, including when a CLI process is interrupted.
pub fn maintenance() -> Result<File> {
    exclusive(Path::new("/run/pug-maintenance.lock"))
        .context("Another Pug maintenance command is running or the lock is unavailable")
}

// Service startup runs during a locked install or upgrade, so it has its own lock.
pub fn service() -> Result<File> {
    exclusive(Path::new("/run/pug-service.lock"))
        .context("A Pug server is already running or the service lock is unavailable")
}

// Protect the short handoff to systemd across CLI and panel processes.
// Existing workers run independently after their unit has started.
pub(crate) fn pause_launches() -> Result<File> {
    exclusive(Path::new(LAUNCH)).context("A task is starting, retry after startup")
}

pub(crate) async fn launch() -> Result<File> {
    let file = open(Path::new(LAUNCH))?;
    loop {
        match file.try_lock_shared() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock) => {
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(error) => return Err(error.into()),
        }
    }
}

fn open(path: &Path) -> Result<File> {
    Ok(File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?)
}

fn exclusive(path: &Path) -> Result<File> {
    let file = open(path)?;
    file.try_lock()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_pauses_handoffs_until_installation_commits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("launch.lock");
        let worker = open(&path)?;
        let install = exclusive(&path)?;
        assert!(worker.try_lock_shared().is_err());
        drop(install);
        worker.try_lock_shared()?;
        open(&path)?.try_lock_shared()?;
        assert!(exclusive(&path).is_err());
        Ok(())
    }

    #[test]
    fn maintenance_excludes_concurrent_writers_across_reinstall() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("pug.lock");
        let guard = exclusive(&file)?;
        assert!(exclusive(&file).is_err());
        drop(guard);
        let _next = exclusive(&file)?;
        Ok(())
    }
}
