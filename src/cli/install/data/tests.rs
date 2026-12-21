mod restore;

use super::*;
use std::os::unix::fs::symlink;

#[test]
fn restored_data_needs_both_files_and_no_host_marker() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    assert!(fresh(root)?);
    fs::write(root.join("config.toml"), "[http]")?;
    assert!(fresh(root).is_err());
    fs::create_dir(root.join("data"))?;
    fs::write(root.join("data/pug.db"), b"database")?;
    assert!(!fresh(root)?);
    assert!(!legacy(root)?);
    symlink(root.join("config.toml"), root.join("data/pug.db-wal"))?;
    assert!(fresh(root).is_err());
    Ok(())
}

#[test]
fn reject_foreign_or_linked_data() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::write(root.join("user-file"), [])?;
    assert!(fresh(root).is_err());
    fs::write(root.join("config.toml"), [])?;
    symlink(root, root.join("data"))?;
    assert!(fresh(root).is_err());
    Ok(())
}

#[test]
fn legacy_cleanup_only_retires_owned_artifacts() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    fs::create_dir(root.join("data"))?;
    fs::write(root.join("config.toml"), "[http]")?;
    fs::write(root.join("data/pug.db"), "database")?;
    fs::create_dir(root.join("cache"))?;
    fs::create_dir(root.join("backup"))?;
    fs::write(root.join("backup/pug"), "old binary")?;
    fs::write(root.join("pug"), "program")?;
    fs::write(root.join("other"), "keep")?;
    assert!(retire_legacy(root).is_err());
    assert!(root.join("pug").exists());
    fs::write(root.join(paths::MARKER), "Pug\n")?;
    retire_legacy(root)?;
    check_root(root)?;
    assert_eq!(fs::read_to_string(root.join("other"))?, "keep");
    for name in ["pug", "backup", "cache", paths::MARKER] {
        assert!(!root.join(name).exists());
    }
    Ok(())
}
