use std::{fs, io::Write, os::unix::fs::PermissionsExt, path::Path, process::Command};

use anyhow::{Context, Result, ensure};
use tempfile::NamedTempFile;

use super::{Plan, plan};

const SERVICE: &str = "pug-reboot.service";
const TIMER: &str = "pug-reboot.timer";
const HEADER: &str = "# Managed by Pug. Edit schedules in the panel.\n";
const UNITS: &str = "/etc/systemd/system";

pub(super) fn systemctl(args: &[&str]) -> Result<()> {
    let result = Command::new("/usr/bin/systemctl").args(args).output()?;
    ensure!(
        result.status.success(),
        "systemctl {} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(())
}

pub fn write(path: &Path, data: &[u8], mode: u32) -> Result<()> {
    let parent = path.parent().context("Invalid destination")?;
    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(data)?;
    staged
        .as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    staged.as_file().sync_all()?;
    staged.persist(path)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Unit {
    Missing,
    Managed(Vec<u8>),
    Foreign,
}

impl Unit {
    fn inspect(path: &Path) -> Result<Self> {
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::Missing),
            Err(e) => Err(e.into()),
            Ok(meta) if meta.is_file() => {
                let contents = fs::read(path)?;
                Ok(if contents.starts_with(HEADER.as_bytes()) {
                    Self::Managed(contents)
                } else {
                    Self::Foreign
                })
            }
            Ok(_) => Ok(Self::Foreign),
        }
    }

    fn managed(&self) -> bool {
        matches!(self, Self::Managed(_))
    }

    fn check(path: &Path, required: bool) -> Result<Self> {
        let unit = Self::inspect(path)?;
        ensure!(
            !required || unit != Unit::Foreign,
            "Unexpected file at {}",
            path.display()
        );
        Ok(unit)
    }

    fn matches(&self, text: &str) -> bool {
        matches!(self, Self::Managed(data) if data == text.as_bytes())
    }

    fn restore(&self, path: &Path) -> Result<()> {
        match self {
            Self::Managed(data) => write(path, data, 0o644)?,
            Self::Missing if Self::inspect(path)?.managed() => fs::remove_file(path)?,
            _ => {}
        }
        Ok(())
    }
}

fn timer(lines: &[String]) -> String {
    format!(
        "{HEADER}[Unit]\nDescription=Pug scheduled reboot\n\n[Timer]\n{}\nAccuracySec=1s\nPersistent=false\nUnit={SERVICE}\n\n[Install]\nWantedBy=timers.target\n",
        lines.join("\n")
    )
}

pub fn sync(plans: &[Plan]) -> Result<()> {
    reconcile(Path::new(UNITS), plans, systemctl)
}

pub fn preflight(plans: &[Plan]) -> Result<()> {
    if plans.iter().any(|plan| plan.enabled) {
        for name in [SERVICE, TIMER] {
            Unit::check(&Path::new(UNITS).join(name), true)?;
        }
    }
    Ok(())
}

fn reconcile(units: &Path, plans: &[Plan], run: impl Fn(&[&str]) -> Result<()>) -> Result<()> {
    let lines = plan::calendar(plans)?;
    let service = units.join(SERVICE);
    let timer_file = units.join(TIMER);
    // Recheck both destinations immediately before changing either one.
    let old_service = Unit::check(&service, !lines.is_empty())?;
    let old_timer = Unit::check(&timer_file, !lines.is_empty())?;
    if lines.is_empty() && !old_service.managed() && !old_timer.managed() {
        return Ok(());
    }

    let enabled = old_timer.managed() && run(&["is-enabled", "--quiet", TIMER]).is_ok();
    let active = old_timer.managed() && run(&["is-active", "--quiet", TIMER]).is_ok();
    let mut activating = false;
    let result = (|| {
        if lines.is_empty() {
            if old_timer.managed() {
                run(&["disable", "--now", TIMER])?;
                fs::remove_file(&timer_file)?;
            }
            if old_service.managed() {
                run(&["stop", SERVICE])?;
                fs::remove_file(&service)?;
            }
            return run(&["daemon-reload"]);
        }

        let unit = format!(
            "{HEADER}[Unit]\nDescription=Pug scheduled reboot\n\n[Service]\nType=oneshot\nExecStart={} scheduled-reboot\n",
            crate::cli::BIN
        );
        let calendar = timer(&lines);
        if !old_service.matches(&unit) || !old_timer.matches(&calendar) {
            write(&service, unit.as_bytes(), 0o644)?;
            write(&timer_file, calendar.as_bytes(), 0o644)?;
            run(&["daemon-reload"])?;
        } else if enabled && active {
            return Ok(());
        }
        activating = true;
        run(&["enable", TIMER])?;
        run(&["restart", TIMER])?;
        run(&["is-active", "--quiet", TIMER])
    })();

    // The target may have had no timer, or used the legacy executable path.
    if let Err(error) = result {
        let rollback = || {
            // Complete the independent cleanup steps even if systemd is down.
            let stop = (activating && !active).then(|| run(&["stop", TIMER]));
            let disable = (activating && !enabled).then(|| run(&["disable", TIMER]));
            let service_result = old_service.restore(&service);
            let timer_result = old_timer.restore(&timer_file);
            let reload = run(&["daemon-reload"]);
            stop.transpose()?;
            disable.transpose()?;
            service_result?;
            timer_result?;
            reload?;
            if enabled {
                run(&["enable", TIMER])?;
            }
            if active {
                run(&["restart", TIMER])?;
            }
            Ok::<_, anyhow::Error>(())
        };
        rollback().with_context(|| format!("Cannot restore reboot units after: {error:#}"))?;
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests;
