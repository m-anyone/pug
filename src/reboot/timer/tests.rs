use super::*;
use std::cell::RefCell;

#[test]
fn restore_only_retires_units_with_the_managed_header() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let timer = dir.path().join(TIMER);
    let service = dir.path().join(SERVICE);
    let other = dir.path().join("foreign");
    fs::write(&timer, "[Unit]")?;
    fs::write(&other, HEADER)?;
    std::os::unix::fs::symlink(&other, &service)?;
    cleanup(dir.path(), false, |_| panic!())?;
    assert_eq!(fs::read_to_string(&timer)?, "[Unit]");
    assert_eq!(fs::read_link(&service)?, other);

    // Either resource can be missing or owned by another administrator.
    fs::write(&timer, HEADER)?;
    cleanup(dir.path(), false, |args| {
        assert!(!args.contains(&SERVICE));
        Ok(())
    })?;
    assert!(!timer.exists());
    assert_eq!(fs::read_link(&service)?, other);
    Ok(())
}

#[test]
fn restore_retries_failed_stops_then_reloads_once() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let timer = dir.path().join(TIMER);
    let service = dir.path().join(SERVICE);
    fs::write(&timer, HEADER)?;
    fs::write(&service, HEADER)?;
    let result = cleanup(dir.path(), false, |args| {
        anyhow::ensure!(args[0] != "stop", "simulated failure");
        Ok(())
    });
    assert!(result.is_err());
    assert!(timer.exists() && service.exists());
    let calls = RefCell::new(Vec::new());
    cleanup(dir.path(), false, |args| {
        calls.borrow_mut().push(args.join(" "));
        Ok(())
    })?;
    assert_eq!(
        calls.into_inner(),
        [
            "disable --now --no-block pug-reboot.timer",
            "stop --no-block pug-reboot.service",
            "daemon-reload",
        ]
    );
    assert!(!timer.exists() && !service.exists());
    cleanup(dir.path(), false, |_| panic!())
}

#[test]
fn restore_retries_reload_after_the_unit_files_are_gone() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let timer = dir.path().join(TIMER);
    let service = dir.path().join(SERVICE);
    fs::write(&timer, HEADER)?;
    fs::write(&service, HEADER)?;
    let result = cleanup(dir.path(), true, |args| {
        anyhow::ensure!(args[0] != "daemon-reload", "simulated failure");
        Ok(())
    });
    assert!(result.is_err());
    assert!(!timer.exists() && !service.exists());

    // The next install sees only reboot.json. Complete the pending reload
    // before allowing migration to delete the last legacy resource.
    let calls = RefCell::new(Vec::new());
    cleanup(dir.path(), true, |args| {
        calls.borrow_mut().push(args.join(" "));
        Ok(())
    })?;
    assert_eq!(calls.into_inner(), ["daemon-reload"]);
    cleanup(dir.path(), false, |_| panic!())
}
