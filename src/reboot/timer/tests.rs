use super::*;
use std::cell::{Cell, RefCell};

fn enabled() -> Plan {
    Plan {
        time: "04:00".into(),
        days: vec![2],
        enabled: true,
    }
}

#[test]
fn external_units_are_never_claimed() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join(TIMER);
    assert_eq!(Unit::inspect(&path)?, Unit::Missing);
    write(&path, b"[Unit]", 0o644)?;
    assert_eq!(Unit::inspect(&path)?, Unit::Foreign);
    let link = dir.path().join(SERVICE);
    assert!(reconcile(dir.path(), &[enabled()], |_| panic!()).is_err());
    assert!(!link.exists());
    assert_eq!(fs::read(&path)?, b"[Unit]");
    let text = timer(&["OnCalendar=Tue *-*-* 04:00:00".into()]);
    write(&path, text.as_bytes(), 0o644)?;
    assert!(Unit::inspect(&path)?.managed());
    std::os::unix::fs::symlink(&path, &link)?;
    assert_eq!(Unit::inspect(&link)?, Unit::Foreign);
    assert!(reconcile(dir.path(), &[enabled()], |_| panic!()).is_err());
    assert_eq!(fs::read_to_string(&path)?, text);
    Ok(())
}

#[test]
fn restore_creates_repairs_and_reuses_the_timer() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let service = dir.path().join(SERVICE);
    let file = dir.path().join(TIMER);
    let calls = RefCell::new(Vec::new());
    let run = |args: &[&str]| {
        calls.borrow_mut().push(args[0].to_owned());
        Ok(())
    };
    reconcile(dir.path(), &[enabled()], run)?;
    assert_eq!(
        calls.take(),
        ["daemon-reload", "enable", "restart", "is-active"]
    );
    let text = fs::read_to_string(&file)?;
    assert!(text.contains("OnCalendar=Tue *-*-* 04:00:00"));
    assert!(text.contains("Persistent=false"));
    let expected = fs::read_to_string(&service)?;
    assert!(expected.contains("ExecStart=/usr/local/lib/pug/pug scheduled-reboot"));

    reconcile(dir.path(), &[enabled()], run)?;
    assert_eq!(calls.take(), ["is-enabled", "is-active"]);

    let inactive = Cell::new(true);
    reconcile(dir.path(), &[enabled()], |args| {
        run(args)?;
        if args[0] == "is-active" {
            ensure!(!inactive.replace(false), "inactive");
        }
        Ok(())
    })?;
    assert_eq!(
        calls.take(),
        ["is-enabled", "is-active", "enable", "restart", "is-active"]
    );

    fs::write(
        &service,
        format!("{HEADER}ExecStart=/opt/pug/pug scheduled-reboot\n"),
    )?;
    reconcile(dir.path(), &[enabled()], run)?;
    assert_eq!(fs::read_to_string(&service)?, expected);
    assert!(calls.take().iter().any(|call| call == "restart"));

    let mut draft = enabled();
    draft.enabled = false;
    reconcile(dir.path(), &[draft], run)?;
    assert!(!service.exists() && !file.exists());
    reconcile(dir.path(), &[], |_| panic!())
}

#[test]
fn failed_cleanup_still_removes_new_unit_files() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let disabled = Cell::new(false);
    let result = reconcile(dir.path(), &[enabled()], |args| {
        if args[0] == "disable" {
            disabled.set(true);
        }
        ensure!(!matches!(args[0], "restart" | "stop"), "systemd failure");
        Ok(())
    });
    assert!(result.is_err());
    assert!(disabled.get());
    assert!(!dir.path().join(SERVICE).exists() && !dir.path().join(TIMER).exists());
    Ok(())
}

#[test]
fn failed_activation_restores_the_previous_units() -> Result<()> {
    for legacy in [false, true] {
        let dir = tempfile::tempdir()?;
        let service = dir.path().join(SERVICE);
        let file = dir.path().join(TIMER);
        let old = format!("{HEADER}ExecStart=/opt/pug/pug scheduled-reboot\n");
        let calendar = timer(&["OnCalendar=Thu *-*-* 04:00:00".into()]);
        if legacy {
            fs::write(&service, &old)?;
            fs::write(&file, &calendar)?;
        }
        let restarted = Cell::new(false);
        let calls = RefCell::new(Vec::new());
        let result = reconcile(dir.path(), &[enabled()], |args| {
            calls.borrow_mut().push(args[0].to_owned());
            if args[0] == "restart" {
                restarted.set(true);
            }
            ensure!(
                args[0] != "is-active" || !restarted.get(),
                "failed health check"
            );
            Ok(())
        });
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("failed health check")
        );
        if legacy {
            assert_eq!(fs::read_to_string(&service)?, old);
            assert_eq!(fs::read_to_string(&file)?, calendar);
            assert_eq!(calls.take().last().unwrap(), "restart");
        } else {
            assert!(!service.exists() && !file.exists());
            assert_eq!(&calls.take()[4..], ["stop", "disable", "daemon-reload"]);
        }
    }
    Ok(())
}
