//! The CLI owns the maintenance lock. Keep the previous executable alive through each restart.

use std::{
    fs::{self, File},
    io,
    os::unix::fs::MetadataExt,
    path::Path,
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
struct Backup {
    version: String,
    sha256: String,
}

fn checksum(path: &Path) -> Result<String> {
    ensure!(
        path.symlink_metadata()?.is_file(),
        "Expected an executable file"
    );
    let mut digest = Sha256::new();
    io::copy(&mut File::open(path)?, &mut digest)?;
    Ok(hex::encode(digest.finalize()))
}

pub(super) fn ensure_installed(root: &Path) -> Result<()> {
    // Compare versions against the executable that will actually be replaced.
    let binary = root.join("pug");
    ensure!(
        std::env::current_exe()?.canonicalize()? == binary.canonicalize()?,
        "Run the installed {} executable",
        binary.display()
    );
    for path in [root, &root.join("backup")] {
        let meta = path.symlink_metadata()?;
        ensure!(
            meta.is_dir() && meta.uid() == 0 && meta.mode() & 0o022 == 0,
            "Unsafe installation directory: {}",
            path.display()
        );
    }
    Ok(())
}

pub(super) fn previous(backup: &Path) -> Result<String> {
    let record: Backup = serde_json::from_slice(
        &fs::read(backup.join("previous.json")).context("No previous installation found")?,
    )?;
    ensure!(
        record.sha256 == checksum(&backup.join("pug"))?,
        "Backup checksum mismatch"
    );
    super::stable(&record.version)?;
    Ok(record.version)
}

pub(super) async fn activate(
    root: &Path,
    candidate: &Path,
    current: &str,
    target: &str,
    restart: impl AsyncFn(&str) -> Result<()>,
) -> Result<()> {
    let binary = root.join("pug");
    let backup = root.join("backup");
    let stage = tempfile::tempdir_in(&backup)?;
    let next = stage.path().join("next");
    let old = stage.path().join("old");
    let metadata = stage.path().join("previous.json");
    let record = Backup {
        version: current.to_owned(),
        sha256: checksum(&binary)?,
    };

    // Stage a private copy on the program filesystem. /var/cache may be on
    // another mount and the final rename must stay atomic.
    fs::copy(candidate, &next)?;
    File::open(&next)?.sync_all()?;
    fs::hard_link(&binary, &old)?;
    fs::write(&metadata, serde_json::to_vec(&record)?)?;
    File::open(&metadata)?.sync_all()?;
    File::open(stage.path())?.sync_all()?;

    fs::rename(&next, &binary)?;
    if let Err(failure) = restart(target).await {
        fs::rename(old, binary)?;
        restart(current).await.with_context(|| {
            format!("Update failed ({failure:#}). Restored Pug {current} but startup failed")
        })?;
        bail!("Update failed ({failure:#}). Restored Pug {current}");
    }
    // Promote the rollback point only after the new service has proved healthy.
    // A failed trial leaves any earlier working backup intact.
    fs::rename(old, backup.join("pug"))?;
    fs::rename(metadata, backup.join("previous.json"))?;
    File::open(&backup)?.sync_all()?;
    File::open(root)?.sync_all()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn installed_program_is_independent_of_the_download_cache() -> Result<()> {
        let program = tempfile::tempdir()?;
        let cache = tempfile::tempdir()?;
        let root = program.path();
        let binary = root.join("pug");
        let download = cache.path().join("release");
        fs::create_dir(root.join("backup"))?;
        fs::write(&binary, "original")?;
        fs::write(&download, "verified")?;
        fs::set_permissions(&download, fs::Permissions::from_mode(0o755))?;

        activate(root, &download, "1.0.0", "2.0.0", async |_| Ok(())).await?;
        fs::write(&download, "other")?;
        assert_eq!(fs::read(&binary)?, b"verified");
        assert_eq!(binary.metadata()?.mode() & 0o777, 0o755);
        Ok(())
    }

    #[tokio::test]
    async fn backup_is_verified_and_can_be_reactivated() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let backup = root.join("backup");
        fs::create_dir(&backup).unwrap();
        fs::write(root.join("pug"), "original").unwrap();
        fs::write(root.join("release"), "new").unwrap();
        activate(root, &root.join("release"), "1.0.0", "2.0.0", async |_| {
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(previous(&backup).unwrap(), "1.0.0");
        assert_eq!(fs::read(root.join("pug")).unwrap(), b"new");

        activate(
            root,
            &backup.join("pug"),
            "2.0.0",
            "1.0.0",
            async |_| Ok(()),
        )
        .await
        .unwrap();
        assert_eq!(fs::read(root.join("pug")).unwrap(), b"original");
        assert_eq!(previous(&backup).unwrap(), "2.0.0");
        fs::write(backup.join("pug"), "damaged").unwrap();
        assert!(previous(&backup).is_err());
    }

    #[tokio::test]
    async fn failed_trial_restarts_previous_binary() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("backup")).unwrap();
        fs::write(root.join("pug"), "0.9.0").unwrap();
        fs::write(root.join("installed"), "1.0.0").unwrap();
        activate(
            root,
            &root.join("installed"),
            "0.9.0",
            "1.0.0",
            async |_| Ok(()),
        )
        .await
        .unwrap();
        fs::write(root.join("candidate"), "2.0.0").unwrap();
        let restarts = std::cell::Cell::new(0);
        for _attempt in 0..2 {
            let result = activate(
                root,
                &root.join("candidate"),
                "1.0.0",
                "2.0.0",
                async |version| {
                    restarts.set(restarts.get() + 1);
                    assert_eq!(fs::read_to_string(root.join("pug"))?, version);
                    ensure!(version == "1.0.0", "Health check failed");
                    Ok(())
                },
            )
            .await;
            assert!(
                result
                    .unwrap_err()
                    .to_string()
                    .contains("Restored Pug 1.0.0")
            );
        }
        assert_eq!(restarts.get(), 4);
        assert_eq!(previous(&root.join("backup")).unwrap(), "0.9.0");
        assert_eq!(fs::read(root.join("backup/pug")).unwrap(), b"0.9.0");
    }
}
