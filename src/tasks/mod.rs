mod dispatch;
mod history;
mod recovery;
mod runner;
pub(crate) mod schedule;
pub(crate) mod storage;
mod store;
#[cfg(test)]
mod tests;
mod units;
mod worker;

use serde::{Deserialize, Serialize};
use sqlx::SqlitePool;

pub(crate) use history::Run;
use schedule::Plan;
pub(crate) use store::Task;
pub(crate) use store::disarm;
pub(crate) use worker::{ensure_idle, run as run_worker};

#[derive(Clone)]
pub(crate) struct Tasks {
    db: SqlitePool,
    allowed: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Definition {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
    pub interpreter: String,
    pub user: String,
    pub timeout: i64,
    // A manual-only task accepts an omitted schedule and stores an empty list.
    #[serde(default)]
    pub plans: Vec<Plan>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum Error {
    #[error("{0}")]
    Invalid(&'static str),
    #[error("Task or run no longer exists")]
    Missing,
    #[error("Task or timezone changed")]
    Conflict,
    #[error("Task already running")]
    Busy,
    #[error("Session revoked")]
    Expired,
    #[error(transparent)]
    Database(#[from] sqlx::Error),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
}

type Result<T> = std::result::Result<T, Error>;

impl Tasks {
    pub(crate) fn new(db: &SqlitePool, config: &crate::config::Tasks) -> Self {
        Self {
            db: db.clone(),
            allowed: config.users.clone(),
        }
    }

    pub(crate) fn users(&self) -> Vec<String> {
        runner::users(&self.allowed)
    }

    // A session may expire or be revoked while the client uploads a script.
    // Check again inside the same transaction that authorizes the change.
    async fn write(&self, token: &str) -> Result<sqlx::Transaction<'static, sqlx::Sqlite>> {
        let mut tx = self.db.begin_with("BEGIN IMMEDIATE").await?;
        if crate::auth::Accounts::session_on(&mut tx, token)
            .await?
            .is_none()
        {
            return Err(Error::Expired);
        }
        Ok(tx)
    }

    fn validate(&self, task: &Definition) -> Result<()> {
        if task.name.trim().is_empty()
            || task.name.chars().count() > 64
            || task.name.contains(char::is_control)
        {
            return Err(Error::Invalid("请填写 1 到 64 个字符的任务名称"));
        }
        if task.code.trim().is_empty() || task.code.len() > 65536 || task.code.contains('\0') {
            return Err(Error::Invalid("请填写有效的脚本内容, 最大 64 KiB"));
        }
        if !matches!(task.interpreter.as_str(), "bash" | "sh" | "python3") {
            return Err(Error::Invalid("请选择支持的脚本解释器"));
        }
        if !self.users().contains(&task.user) {
            return Err(Error::Invalid("请选择主机允许的执行用户"));
        }
        if !(1..=1440).contains(&task.timeout) {
            return Err(Error::Invalid("超时时间应为 1 到 1440 分钟"));
        }
        schedule::validate(&task.plans).map_err(Error::Invalid)
    }
}

pub(crate) fn preview(plans: &[Plan], zone: &str, now: i64) -> Result<Vec<i64>> {
    schedule::validate(plans).map_err(Error::Invalid)?;
    let next = schedule::next(plans, zone, now)?;
    if next.is_empty() && plans.iter().any(|p| p.enabled) {
        return Err(Error::Invalid("当前时区暂无可用的运行时间, 请调整计划"));
    }
    Ok(next)
}

fn validate_key(key: Option<&str>) -> Result<()> {
    if key.is_some_and(|k| {
        k.len() != 32
            || !k
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }) {
        return Err(Error::Invalid("请检查任务请求标识"));
    }
    Ok(())
}
