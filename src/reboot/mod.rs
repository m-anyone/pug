pub mod history;
mod plan;
mod timer;

use std::{fs, path::Path, process::Command};

use crate::{cli, system};
use anyhow::{Context, Result, ensure};
pub use plan::Plan;
use serde::Serialize;
use sha2::{Digest, Sha256};

const FILE: &str = "/opt/pug/data/reboot.json";

#[derive(Debug, Serialize)]
pub struct Schedule {
    pub revision: String,
    pub timezone: String,
    pub plans: Vec<Plan>,
}

#[derive(Debug, thiserror::Error)]
#[error("Reboot schedule or system timezone changed")]
pub struct Conflict(pub Schedule);

#[derive(Debug, thiserror::Error)]
#[error("Invalid reboot schedule")]
pub struct Invalid;

fn load(path: &Path, timezone: String) -> Result<Schedule> {
    let plans: Vec<Plan> = match path.symlink_metadata() {
        Ok(meta) => {
            ensure!(
                meta.is_file(),
                "Expected a regular file at {}",
                path.display()
            );
            serde_json::from_slice(&fs::read(path)?)?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(e) => return Err(e.into()),
    };
    plan::validate(&plans)?;
    // The same wall-clock schedule has different effects when the timezone changes.
    let revision = hex::encode(Sha256::digest(serde_json::to_vec(&(&timezone, &plans))?));
    Ok(Schedule {
        revision,
        timezone,
        plans,
    })
}

// Check both unit paths before starting a restored server. The maintenance
// lock keeps the saved plans stable until the service passes its health check.
pub fn prepare_restore() -> Result<Vec<Plan>> {
    let saved = load(Path::new(FILE), system::local_timezone()).context(FILE)?;
    timer::preflight(&saved.plans)?;
    Ok(saved.plans)
}

pub use timer::sync as restore;

pub async fn read() -> Result<Schedule> {
    tokio::task::spawn_blocking(|| {
        let _read = system::SETTINGS_LOCK.blocking_read();
        load(Path::new(FILE), system::local_timezone())
    })
    .await?
}

pub async fn save(revision: String, plans: Vec<Plan>) -> Result<Schedule> {
    plan::validate(&plans).map_err(|_| Invalid)?;
    // The complete systemd operation runs to completion if the browser disconnects.
    tokio::task::spawn_blocking(move || {
        let _write = system::SETTINGS_LOCK.blocking_write();
        let _lock = cli::lock::maintenance()?;
        apply(
            Path::new(FILE),
            system::local_timezone(),
            &revision,
            &plans,
            timer::sync,
        )
    })
    .await?
}

fn apply(
    path: &Path,
    timezone: String,
    revision: &str,
    plans: &[Plan],
    sync: impl Fn(&[Plan]) -> Result<()>,
) -> Result<Schedule> {
    let old = load(path, timezone.clone())?;
    if old.revision != revision {
        return Err(Conflict(old).into());
    }
    let data = serde_json::to_vec_pretty(plans)?;
    // Commit only after systemd accepts the schedule. The maintenance lock prevents
    // either timer from acting on an uncommitted schedule.
    if let Err(failure) = sync(plans).and_then(|()| timer::write(path, &data, 0o600)) {
        sync(&old.plans).with_context(|| format!("Cannot restore timer after: {failure:#}"))?;
        return Err(failure);
    }
    load(path, timezone)
}

// Uninstall keeps the user's plans as disabled drafts. Reinstall requires opt-in.
pub fn disarm(purge: bool) -> Result<()> {
    let file = Path::new(FILE);
    // A crash while committing the first plan can leave units without a JSON file.
    timer::sync(&[])?;
    if !purge && file.try_exists()? {
        let mut saved = load(file, system::local_timezone())?;
        for plan in &mut saved.plans {
            plan.enabled = false;
        }
        timer::write(file, &serde_json::to_vec_pretty(&saved.plans)?, 0o600)?;
    }
    Ok(())
}

fn request_reboot() -> Result<()> {
    // Wait for systemd to accept the request, then let it shut down Pug.
    timer::systemctl(&["--no-block", "reboot"])
}

pub async fn now() -> Result<()> {
    tokio::task::spawn_blocking(|| {
        // Share the maintenance lock with scheduled reboots and configuration writes.
        let _lock = cli::lock::maintenance()?;
        request_reboot()
    })
    .await?
}

pub fn run_due() -> Result<()> {
    ensure!(
        std::env::var_os("INVOCATION_ID").is_some(),
        "Expected a systemd timer invocation"
    );
    let _lock = cli::lock::maintenance()?;
    let saved = load(Path::new(FILE), system::local_timezone())?;
    // A suspended machine can deliver an elapsed calendar event after waking.
    // Verify that this exact local weekday and minute are still armed.
    let output = Command::new("/usr/bin/date")
        .env_remove("TZ")
        .arg("+%u %H:%M")
        .output()?;
    ensure!(output.status.success(), "Cannot check system time");
    let text = std::str::from_utf8(&output.stdout)?.trim();
    let (day, clock) = text.split_once(' ').context("Invalid system time")?;
    if plan::due(&saved.plans, day.parse()?, clock) {
        request_reboot()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restored_plans_require_valid_data_and_a_regular_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("reboot.json");
        let saved = || load(&path, "Asia/Shanghai".into());
        assert!(saved()?.plans.is_empty());
        fs::write(&path, br#"[{"time":"29:00","days":[1],"enabled":true}]"#)?;
        assert!(saved().is_err());
        fs::write(&path, br#"[{"time":"03:00","days":[1],"enabled":true}]"#)?;
        assert_eq!(
            plan::calendar(&saved()?.plans)?,
            ["OnCalendar=Mon *-*-* 03:00:00"]
        );
        let link = dir.path().join("link");
        std::os::unix::fs::symlink(&path, &link)?;
        assert!(load(&link, "UTC".into()).is_err());
        Ok(())
    }

    #[test]
    fn stale_edits_timezone_changes_and_failed_reloads() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("plans");
        let previous = load(&path, "UTC".into())?;
        let item = Plan {
            time: "04:12".to_owned(),
            days: vec![7],
            enabled: true,
        };
        let saved = apply(&path, "UTC".into(), &previous.revision, &[item], |_| Ok(()))?;
        for (tz, revision) in [
            ("UTC", &previous.revision),
            ("Asia/Shanghai", &saved.revision),
        ] {
            let err = apply(&path, tz.into(), revision, &[], |_| {
                panic!("a stale edit reached systemd")
            })
            .unwrap_err();
            assert!(err.is::<Conflict>());
        }
        let restored = std::cell::Cell::new(false);
        let failed = apply(&path, "UTC".into(), &saved.revision, &[], |plans| {
            ensure!(!plans.is_empty(), "simulated failure");
            restored.set(plans == saved.plans);
            Ok(())
        });
        assert!(failed.is_err() && restored.get());
        assert_eq!(load(&path, "UTC".into())?.revision, saved.revision);
        Ok(())
    }
}
