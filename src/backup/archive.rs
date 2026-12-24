use super::Destination;
use anyhow::{Context, Result, ensure};
use std::{
    fs::Permissions,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Stdio,
};
use tempfile::NamedTempFile;
use tokio::process::Command;

pub(super) async fn publish(stage: &Path, target: Destination) -> Result<PathBuf> {
    let dir = target.directory.pinned();
    let path = dir.join(&target.filename);
    let display = target.directory.path.join(&target.filename);
    let output = NamedTempFile::new_in(&dir).context("无法在保存目录创建临时归档")?;
    let file = output.as_file();
    file.set_permissions(Permissions::from_mode(0o600))?;
    let meta = file.metadata()?;
    ensure!(
        meta.mode() & 0o777 == 0o600 && meta.uid() == unsafe { libc::geteuid() },
        "保存目录需要支持私有文件权限 (0600)"
    );

    // No caller-controlled strings are passed to tar. A failed compressor
    // leaves only the private temporary file, which is removed on drop.
    let status = Command::new("/usr/bin/tar")
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("COPYFILE_DISABLE", "1")
        .args(["-czf", "-", "pug"])
        .current_dir(stage)
        .stdin(Stdio::null())
        .stdout(file.try_clone()?)
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .context("无法启动 tar, 请检查 tar 和 gzip")?;
    ensure!(
        status.success() && file.metadata()?.len() > 0,
        "归档失败, 请检查磁盘空间和 gzip"
    );
    file.sync_all()?;
    output
        .persist_noclobber(&path)
        .map_err(|err| err.error)
        .with_context(|| format!("无法保存 {}, 请核对文件名和目录权限", display.display()))?;
    target
        .directory
        .sync()
        .context("归档已写入, 请检查保存目录的同步状态")?;
    // A mount or directory can move during compression. Only report success
    // if the displayed path still leads to the actual file that we wrote.
    let saved = display
        .symlink_metadata()
        .context("保存位置已变更, 请检查备份目录")?;
    ensure!(
        saved.dev() == meta.dev() && saved.ino() == meta.ino(),
        "备份文件已变更, 请检查保存位置"
    );
    Ok(display)
}
