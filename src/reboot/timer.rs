//! Retire the old systemd scheduler, including partially installed pairs.
use std::{fs, path::Path};

use anyhow::Result;

const SERVICE: &str = "pug-reboot.service";
const TIMER: &str = "pug-reboot.timer";
const HEADER: &str = "# Managed by Pug. Edit schedules in the panel.\n";
const UNITS: &str = "/etc/systemd/system";

fn managed(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_file() => Ok(fs::read(path)?.starts_with(HEADER.as_bytes())),
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn pending() -> Result<bool> {
    let units = Path::new(UNITS);
    Ok(managed(&units.join(TIMER))? || managed(&units.join(SERVICE))?)
}

pub(crate) fn retire() -> Result<()> {
    retire_pending(false)
}

pub(super) fn retire_pending(has_schedule_file: bool) -> Result<()> {
    cleanup(Path::new(UNITS), has_schedule_file, crate::cli::systemctl)
}

fn cleanup(
    units: &Path,
    has_schedule_file: bool,
    run: impl Fn(&[&str]) -> Result<()>,
) -> Result<()> {
    let timer = units.join(TIMER);
    let service = units.join(SERVICE);
    let remove_timer = managed(&timer)?;
    let remove_service = managed(&service)?;
    // The JSON remains until daemon-reload succeeds. A previous attempt may
    // have removed both files while systemd still remembers the old units.
    if !has_schedule_file && !remove_timer && !remove_service {
        return Ok(());
    }
    // Keep both files until the manager accepts the stops. During early boot
    // avoid waiting for jobs that may themselves depend on this service.
    if remove_timer {
        run(&["disable", "--now", "--no-block", TIMER])?;
    }
    if remove_service {
        run(&["stop", "--no-block", SERVICE])?;
    }
    if remove_timer {
        fs::remove_file(timer)?;
    }
    if remove_service {
        fs::remove_file(service)?;
    }
    run(&["daemon-reload"])
}

#[cfg(test)]
mod tests;
