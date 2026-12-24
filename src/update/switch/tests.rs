use super::*;
use std::os::unix::fs::PermissionsExt;

// Model a staged release that accepts a particular source and reports its baked-in list.
fn executable(path: &Path, source: &str, version: &str, sources: &str) -> Result<()> {
    let script = format!(
        r#"#!/bin/sh
[ "$1" = check-upgrade-from ] && [ "$2" = '{source}' ] || exit 1
echo '{version}'
echo '{sources}'
"#
    );
    fs::write(path, script)?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    Ok(())
}

fn download<'a>(path: &'a Path, source: &'a str, version: &str) -> Result<Candidate<'a>> {
    executable(path, source, version, source)?;
    Ok(Candidate::Upgrade {
        path,
        sources: source,
    })
}

#[tokio::test]
async fn installed_program_is_independent_of_the_download_cache() -> Result<()> {
    let program = tempfile::tempdir()?;
    let cache = tempfile::tempdir()?;
    let root = program.path();
    let binary = root.join("pug");
    let file = cache.path().join("release");
    fs::create_dir(root.join("backup"))?;
    fs::write(&binary, "original")?;
    let candidate = download(&file, "1.0.0", "2.0.0")?;
    let verified = fs::read(&file)?;
    activate(root, candidate, "1.0.0", "2.0.0", async |_| Ok(())).await?;
    fs::write(&file, "other")?;
    assert_eq!(fs::read(&binary)?, verified);
    assert_eq!(binary.metadata()?.mode() & 0o777, 0o755);
    Ok(())
}

#[tokio::test]
async fn backup_is_verified_and_can_be_reactivated() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let backup = root.join("backup");
    fs::create_dir(&backup)?;
    fs::write(root.join("pug"), "original")?;
    let file = root.join("release");
    let candidate = download(&file, "1.0.0", "2.0.0")?;
    activate(root, candidate, "1.0.0", "2.0.0", async |_| Ok(())).await?;
    assert_eq!(previous(&backup)?, "1.0.0");
    assert_eq!(fs::read(root.join("pug"))?, fs::read(&file)?);

    activate(root, Candidate::Backup, "2.0.0", "1.0.0", async |_| Ok(())).await?;
    assert_eq!(fs::read(root.join("pug"))?, b"original");
    assert_eq!(previous(&backup)?, "2.0.0");
    fs::write(backup.join("pug"), "damaged")?;
    assert!(previous(&backup).is_err());
    Ok(())
}

#[tokio::test]
async fn restore_rejected_candidate_preserves_installed_program_and_rollback_point() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let backup = root.join("backup");
    fs::create_dir(&backup)?;
    fs::write(root.join("pug"), "original")?;
    let file = root.join("release");
    let first = download(&file, "1.0.0", "1.0.1")?;
    activate(root, first, "1.0.0", "1.0.1", async |_| Ok(())).await?;
    let installed = fs::read(root.join("pug"))?;
    let sources = (1..=30)
        .rev()
        .map(|i| format!("1.0.{i}"))
        .collect::<Vec<_>>()
        .join(",");
    let upgrade = || Candidate::Upgrade {
        path: &file,
        sources: &sources,
    };

    // Check a rejected source, a different target, then a different but valid list.
    for (source, target, embedded) in [
        ("1.0.2", "1.0.31", sources.as_str()),
        ("1.0.1", "1.0.32", &sources),
        ("1.0.1", "1.0.31", "1.0.1"),
    ] {
        executable(&file, source, target, embedded)?;
        let error = activate(root, upgrade(), "1.0.1", "1.0.31", async |_| {
            panic!("Unexpected service restart")
        })
        .await
        .unwrap_err();
        assert!(error.to_string().contains("compatibility"));
        assert_eq!(fs::read(root.join("pug"))?, installed);
        assert_eq!(previous(&backup)?, "1.0.0");
        assert_eq!(fs::read(backup.join("pug"))?, b"original");
        assert_eq!(fs::read_dir(&backup)?.count(), 2);
    }
    executable(&file, "1.0.1", "1.0.31", &sources)?;
    activate(root, upgrade(), "1.0.1", "1.0.31", async |_| Ok(())).await?;
    assert_eq!(previous(&backup)?, "1.0.1");
    assert_eq!(fs::read(backup.join("pug"))?, installed);
    Ok(())
}

#[tokio::test]
async fn failed_trial_restarts_previous_binary() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("backup"))?;
    fs::write(root.join("pug"), "0.9.0")?;
    let file = root.join("installed");
    let installed = download(&file, "0.9.0", "1.0.0")?;
    activate(root, installed, "0.9.0", "1.0.0", async |_| Ok(())).await?;
    let next = root.join("candidate");
    let restarts = std::cell::Cell::new(0);
    for _attempt in 0..2 {
        let candidate = download(&next, "1.0.0", "2.0.0")?;
        let result = activate(root, candidate, "1.0.0", "2.0.0", async |version| {
            restarts.set(restarts.get() + 1);
            let expected = if version == "1.0.0" { &file } else { &next };
            assert_eq!(fs::read(root.join("pug"))?, fs::read(expected)?);
            ensure!(version == "1.0.0", "Health check failed");
            Ok(())
        })
        .await;
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Restored Pug 1.0.0")
        );
    }
    assert_eq!(restarts.get(), 4);
    assert_eq!(previous(&root.join("backup"))?, "0.9.0");
    assert_eq!(fs::read(root.join("backup/pug"))?, b"0.9.0");
    Ok(())
}
