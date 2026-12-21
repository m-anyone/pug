//! Only claim host resources created by Pug. The original service and link
//! are recognized exactly so an in-place migration can be reversed.
use super::paths::{self, LINK, SERVICE, UNIT};
use crate::cli::{BIN, CACHE, PROGRAM};
use anyhow::{Result, ensure};
use std::{fs, path::Path, process::Command};

pub const OLD_BIN: &str = "/opt/pug/pug";

pub fn old_service() -> String {
    SERVICE.replace(BIN, OLD_BIN)
}

#[derive(PartialEq, Debug, Clone, Copy)]
pub enum Entry {
    Missing,
    Current,
    Legacy,
}

impl Entry {
    fn link(path: &Path, legacy: bool) -> Result<Self> {
        if !paths::exists(path)? {
            return Ok(Self::Missing);
        }
        let target = fs::read_link(path)?;
        if target == Path::new(BIN) {
            return Ok(Self::Current);
        }
        ensure!(
            legacy && target == Path::new(OLD_BIN),
            "Unexpected CLI link at {}",
            path.display()
        );
        Ok(Self::Legacy)
    }

    fn unit(path: &Path, legacy: bool) -> Result<Self> {
        if !paths::exists(path)? {
            return Ok(Self::Missing);
        }
        paths::check_file(path)?;
        let content = fs::read_to_string(path)?;
        if content == SERVICE {
            return Ok(Self::Current);
        }
        ensure!(
            legacy && content == old_service(),
            "Unexpected service at {}",
            path.display()
        );
        Ok(Self::Legacy)
    }
}

pub struct Program {
    pub binary: bool,
    pub link: Entry,
    pub unit: Entry,
}

impl Program {
    pub fn inspect(legacy: bool) -> Result<Self> {
        let dir = Path::new(PROGRAM);
        let managed = paths::exists(dir)?;
        if managed {
            paths::check_dir(dir)?;
            ensure!(
                paths::marked(dir)?,
                "Unmanaged installation directory: {PROGRAM}"
            );
        }
        let binary = paths::exists(Path::new(BIN))?;
        if binary {
            paths::check_file(Path::new(BIN))?;
        }
        for dir in [dir.join("backup"), CACHE.into()] {
            if paths::exists(&dir)? {
                paths::check_dir(&dir)?;
                ensure!(
                    managed || fs::read_dir(&dir)?.next().is_none(),
                    "Directory already in use: {}",
                    dir.display()
                );
            }
        }
        Ok(Self {
            binary,
            link: Entry::link(Path::new(LINK), legacy)?,
            unit: Entry::unit(Path::new(UNIT), legacy)?,
        })
    }

    pub fn absent(&self) -> bool {
        !self.binary && self.link == Entry::Missing && self.unit == Entry::Missing
    }

    pub fn complete(&self) -> bool {
        self.binary && self.link == Entry::Current && self.unit == Entry::Current
    }
}

pub fn service_state(action: &str) -> Result<bool> {
    Ok(Command::new("/usr/bin/systemctl")
        .args([action, "--quiet", "pug.service"])
        .status()?
        .success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn only_recognized_units_and_links_can_be_replaced() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let unit = dir.path().join("pug.service");
        let link = dir.path().join("pug");
        assert_eq!(Entry::link(&link, false)?, Entry::Missing);
        assert_eq!(Entry::unit(&unit, false)?, Entry::Missing);
        symlink(OLD_BIN, &link)?;
        fs::write(&unit, old_service())?;
        assert!(Entry::link(&link, false).is_err());
        assert!(Entry::unit(&unit, false).is_err());
        assert_eq!(Entry::link(&link, true)?, Entry::Legacy);
        assert_eq!(Entry::unit(&unit, true)?, Entry::Legacy);
        fs::write(&unit, SERVICE)?;
        assert!(SERVICE.contains(&format!("ExecStart={BIN} serve")));
        assert_eq!(Entry::unit(&unit, false)?, Entry::Current);
        fs::write(&unit, "foreign")?;
        assert!(Entry::unit(&unit, true).is_err());
        let other = dir.path().join("other");
        symlink("/usr/bin/other", &other)?;
        assert!(Entry::link(&other, true).is_err());
        Ok(())
    }
}
