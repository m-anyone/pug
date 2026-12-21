use anyhow::{Context, Result, ensure};
use tokio::process::Command;

const DYNAMIC: &str = "pug-task";

// NSS can resolve a directory account even when /etc/passwd has no entry.
// Check the identity systemd actually selected before it reads any script.
// Ubuntu reserves 61184..65519 for dynamic users and their matching groups.
// Keep the entire launcher on one ExecStart line in the transient unit.
pub(super) const CHECK_DYNAMIC: &str = concat!(
    r#"uid=$(/usr/bin/id -u) && [ "$uid" -ge 61184 ] && [ "$uid" -le 65519 ] && "#,
    r#"[ "$uid" = "$(/usr/bin/id -g)" ] || { echo '请检查 pug-task 动态用户和用户组' >&2; exit 126; }; "#,
);

#[derive(Debug, PartialEq)]
pub(super) enum Identity {
    Dynamic,
    Local { uid: u32, gid: u32 },
}

impl Identity {
    pub(super) fn resolve(name: &str, passwd: &str) -> Result<Self> {
        let record = passwd.lines().find_map(|line| {
            let (user, rest) = line.split_once(':')?;
            (user == name).then_some(rest)
        });
        if name == DYNAMIC {
            // DynamicUser would silently use an existing static account, even
            // if its UID was 0. Reserve this name for the dynamic identity.
            ensure!(record.is_none(), "pug-task 与本地用户重名, 请核对执行用户");
            return Ok(Self::Dynamic);
        }
        ensure!(
            name != "root"
                && name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')),
            "执行用户名称无效"
        );
        let mut fields = record.context("找不到执行用户")?.split(':').skip(1);
        let mut read_id = || {
            fields
                .next()
                .and_then(|v| v.parse::<u32>().ok())
                .filter(|&id| id != 0 && id != u32::MAX)
                .context("请选择普通用户和普通用户组")
        };
        Ok(Self::Local {
            uid: read_id()?,
            gid: read_id()?,
        })
    }

    pub(super) fn apply(self, command: &mut Command) {
        match self {
            Self::Dynamic => {
                command.args([
                    "--uid=pug-task",
                    "--property=DynamicUser=yes",
                    "--property=StateDirectory=pug-task",
                    "--property=StateDirectoryMode=0700",
                    "--working-directory=/var/lib/pug-task",
                    "--setenv=HOME=/var/lib/pug-task",
                ]);
            }
            Self::Local { uid, gid } => {
                // Use the validated numeric IDs even if the name changes before launch.
                command
                    .arg(format!("--uid={uid}"))
                    .arg(format!("--gid={gid}"))
                    .arg("--property=WorkingDirectory=~");
            }
        }
    }
}

pub(crate) fn users(configured: &[String]) -> Vec<String> {
    let Ok(passwd) = std::fs::read_to_string("/etc/passwd") else {
        return Vec::new();
    };
    allowed(configured, &passwd)
}

pub(super) fn allowed(configured: &[String], passwd: &str) -> Vec<String> {
    let mut result = Vec::new();
    for name in std::iter::once(DYNAMIC).chain(configured.iter().map(String::as_str)) {
        if !result.iter().any(|s| s == name) && Identity::resolve(name, passwd).is_ok() {
            result.push(name.to_owned());
        }
    }
    result
}
