use sqlx::types::Json;

use super::{Action, Error, Result, Run, Tasks, schedule, store::Record};
use crate::{
    audit::{Actor, Category, Outcome},
    system,
};

pub(super) enum Trigger<'a> {
    Manual(&'a str, Option<&'a str>),
    Reboot(&'a str, &'a str),
    Scheduled(i64, Option<Action>),
}

impl Trigger<'_> {
    pub(super) fn action(&self) -> Option<Action> {
        match self {
            Self::Manual(..) => None,
            Self::Reboot(..) => Some(Action::Reboot),
            Self::Scheduled(_, action) => *action,
        }
    }
}

impl Tasks {
    // Elect exactly one executor in the same transaction that verifies the
    // saved revision and reserves this minute or manual request ID.
    pub(super) async fn claim(
        &self,
        id: i64,
        base: &str,
        trigger: Trigger<'_>,
    ) -> Result<Option<(Run, bool)>> {
        let _guard = system::SETTINGS_LOCK.read().await;
        let (mut tx, actor) = match trigger {
            Trigger::Manual(token, _) | Trigger::Reboot(token, _) => self.write(token).await?,
            Trigger::Scheduled(..) => (
                self.db.begin_with("BEGIN IMMEDIATE").await?,
                Actor::local("调度器"),
            ),
        };
        let zone = system::local_timezone();
        let row = Record::read(&mut tx, id).await?;
        row.check(base, &zone)?;
        let now = system::unix_time() as i64;
        // Only the dedicated confirmation endpoint can request a manual reboot.
        if row.definition.action != trigger.action() {
            return Err(Error::Invalid("请核对任务类型和运行操作"));
        }
        let (source, key) = match trigger {
            Trigger::Manual(_, key) => ("manual", key),
            Trigger::Reboot(_, key) => ("manual", Some(key)),
            Trigger::Scheduled(when, _) => {
                // Preview starts at the next minute. A late tick after a save
                // must not execute the new script for a slot that already began.
                if now / 60 != when / 60
                    || row.saved_minute == now / 60
                    || !schedule::due(&row.definition.plans, &zone, now)?
                {
                    return Ok(None);
                }
                ("scheduled", None)
            }
        };
        if let Some(key) = key
            && let Some(run) = Run::retry(&mut tx, &row.task_key, key, base).await?
        {
            return Ok(Some((run, false)));
        }
        let manual = !matches!(trigger, Trigger::Scheduled(..));
        let active = Run::active(&mut tx, id).await?;
        if active && manual {
            return Err(Error::Busy);
        }
        let task = row.definition;
        let (status, reason) = if active {
            ("skipped", "上次运行仍在进行")
        } else if task.action.is_some() {
            task.validate_preset()?;
            ("running", "")
        } else if !self.users().contains(&task.user) {
            if manual {
                return Err(Error::Invalid("执行用户已不可用"));
            }
            ("skipped", "执行用户已不可用")
        } else {
            ("running", "")
        };
        let run = sqlx::query_as::<_, Run>(
            "INSERT INTO history.task_run (task_id,task_key,name,user,revision,trigger,started_at,status,output,request_id)
             VALUES (?,?,?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING RETURNING *"
        )
        .bind(id)
        .bind(&row.task_key)
        .bind(&task.name)
        .bind(&task.user)
        .bind(base)
        .bind(source)
        .bind(now)
        .bind(status)
        .bind(reason)
        .bind(key)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(run) = run else { return Ok(None) };
        if status == "running" && task.action.is_none() {
            sqlx::query("INSERT INTO history.task_worker(run_id, definition) VALUES (?, ?)")
                .bind(run.id)
                .bind(Json(&task))
                .execute(&mut *tx)
                .await?;
        }
        // Record only the winning claim. The reboot request can terminate
        // this process immediately, before the client receives a response.
        if status == "skipped" {
            // A skipped claim is final on insertion, before any status update.
            let detail = format!("任务 #{id} {}, 运行 #{}, {reason}", task.name, run.id);
            actor
                .write(
                    &mut tx,
                    Category::Tasks,
                    Outcome::Failure,
                    "跳过计划任务",
                    &detail,
                )
                .await?;
        } else if manual || task.action.is_some() {
            let action = match (manual, task.action) {
                (false, _) => "触发定时重启",
                (true, Some(Action::Reboot)) => "手动触发重启",
                (true, None) => "手动运行脚本",
            };
            let detail = format!("任务 #{id} {}, 运行 #{}", task.name, run.id);
            actor
                .write(&mut tx, Category::Tasks, Outcome::Info, action, &detail)
                .await?;
        }
        Run::prune(&mut tx, &row.task_key).await?;
        tx.commit().await?;
        Ok(Some((run, status == "running")))
    }
}
