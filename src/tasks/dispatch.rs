use sqlx::types::Json;
use std::time::Duration;

use super::{
    Error, Plan, Result, Run, Tasks,
    recovery::HANDOFF,
    runner, schedule,
    store::{Record, revision},
    validate_key, worker,
};
use crate::system;

pub(super) enum Trigger<'a> {
    Manual(&'a str, Option<&'a str>),
    Scheduled(i64),
}

impl Tasks {
    pub(crate) async fn start(&self) -> Result<()> {
        self.start_recovery().await?;
        let tasks = self.clone();
        tokio::spawn(async move {
            // Re-anchor each tick to the host wall clock. After a suspension
            // only consider the current minute, never backfill missed slots.
            loop {
                let wait = 60 - system::unix_time() % 60;
                tokio::time::sleep(Duration::from_secs(wait)).await;
                if let Err(err) = tasks.tick().await {
                    tracing::error!(?err, "Task scheduling failed");
                }
            }
        });
        Ok(())
    }

    pub(super) async fn tick(&self) -> Result<()> {
        let zone = system::local_timezone();
        let now = system::unix_time() as i64;
        // Only scheduled tasks need a minute check. Manual runs read the saved
        // definition directly, including after a restore with no plans field.
        let rows = sqlx::query_as::<_, (i64, i64, Json<Vec<Plan>>)>(
            "SELECT id,version,json_extract(definition,'$.plans') FROM task
             WHERE json_array_length(definition,'$.plans') > 0",
        )
        .fetch_all(&self.db)
        .await?;
        for (id, version, plans) in rows {
            match schedule::due(&plans, &zone, now) {
                Ok(true) => {
                    let base = revision(id, version, &zone);
                    if let Err(err) = self.dispatch(id, &base, Trigger::Scheduled(now)).await {
                        tracing::warn!(id, ?err, "Scheduled task could not start");
                    }
                }
                Ok(false) => (),
                Err(err) => tracing::error!(id, ?err, "Invalid stored schedule"),
            }
        }
        Ok(())
    }

    pub(crate) async fn manual(
        &self,
        token: String,
        id: i64,
        base: String,
        key: Option<String>,
    ) -> Result<Run> {
        validate_key(key.as_deref())?;
        let tasks = self.clone();
        // Keep the claim and worker launch together even if the POST disconnects.
        tokio::spawn(async move {
            tasks
                .dispatch(id, &base, Trigger::Manual(&token, key.as_deref()))
                .await?
                .ok_or(Error::Conflict)
        })
        .await
        .map_err(anyhow::Error::from)?
    }

    async fn dispatch(&self, id: i64, base: &str, trigger: Trigger<'_>) -> Result<Option<Run>> {
        let scheduled = matches!(trigger, Trigger::Scheduled(_));
        let handoff = HANDOFF.read().await;
        let Some((run, launch)) = self.claim(id, base, trigger).await? else {
            return Ok(None);
        };
        if launch {
            if scheduled {
                // A slow systemd start must not consume the minute allocated
                // to claiming the remaining schedules. Keep the handoff guarded.
                let tasks = self.clone();
                let run_id = run.id;
                tokio::spawn(async move {
                    let _guard = handoff;
                    if let Err(error) = tasks.launch(run_id).await {
                        tracing::error!(run_id, ?error, "Cannot record task launch failure");
                    }
                });
            } else {
                self.launch(run.id).await?;
            }
        }
        Ok(Some(run))
    }

    async fn launch(&self, run_id: i64) -> Result<()> {
        if let Err(error) = worker::launch(run_id).await {
            let failure = runner::Outcome {
                status: "failed".into(),
                exit_code: None,
                output: format!("{error:#}"),
            };
            self.finish(run_id, 0, &failure).await?;
        }
        Ok(())
    }

    // Only the transaction that saves a new snapshot may start a worker.
    pub(super) async fn claim(
        &self,
        id: i64,
        base: &str,
        trigger: Trigger<'_>,
    ) -> Result<Option<(Run, bool)>> {
        let _guard = system::SETTINGS_LOCK.read().await;
        let mut tx = match trigger {
            Trigger::Manual(token, _) => self.write(token).await?,
            Trigger::Scheduled(_) => self.db.begin_with("BEGIN IMMEDIATE").await?,
        };
        let zone = system::local_timezone();
        let row = Record::read(&mut tx, id).await?;
        row.check(base, &zone)?;
        let now = system::unix_time() as i64;
        let (source, key) = match trigger {
            Trigger::Manual(_, key) => {
                if let Some(key) = key
                    && let Some(run) = Run::retry(&mut tx, key, base).await?
                {
                    return Ok(Some((run, false)));
                }
                ("manual", key)
            }
            Trigger::Scheduled(when) => {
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
        let active = Run::active(&mut tx, id).await?;
        if active && matches!(trigger, Trigger::Manual(..)) {
            return Err(Error::Busy);
        }
        let task = row.definition;
        let (status, reason) = if active {
            ("skipped", "上次运行仍在进行")
        } else if !self.users().contains(&task.user) {
            if matches!(trigger, Trigger::Manual(..)) {
                return Err(Error::Invalid("执行用户已不可用"));
            }
            ("skipped", "执行用户已不可用")
        } else {
            ("running", "")
        };
        let run = sqlx::query_as::<_, Run>(
            "INSERT INTO history.task_run (task_id,name,user,revision,trigger,started_at,status,output,request_id)
             VALUES (?,?,?,?,?,?,?,?,?) ON CONFLICT DO NOTHING RETURNING *"
        )
        .bind(id)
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
        if status == "running" {
            sqlx::query("INSERT INTO history.task_worker(run_id, definition) VALUES (?, ?)")
                .bind(run.id)
                .bind(Json(&task))
                .execute(&mut *tx)
                .await?;
        }
        Run::prune(&mut tx, id).await?;
        tx.commit().await?;
        Ok(Some((run, status == "running")))
    }
}
