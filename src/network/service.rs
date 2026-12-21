mod worker;

use super::{
    AccessPoint, Action, Backend, Device, Overview, Wifi,
    backend::{Host, Outcome, strongest},
    history,
    interfaces::{self, Sampler},
    monitor::{Observation, State, event},
};
use sqlx::SqlitePool;
use std::{collections::HashMap, sync::Arc, time::Duration};
use tokio::{sync::Mutex, time::timeout};

const STORAGE: &str = "保存 Wi-Fi 本机记录失败";
const BUSY: &str = "正在执行其他 Wi-Fi 操作, 请稍后重试";
#[derive(Default)]
struct Observers {
    generation: u64,
    cards: HashMap<String, Observation>,
}

#[derive(Clone)]
pub struct Network {
    pool: SqlitePool,
    sampler: Arc<std::sync::Mutex<Sampler>>,
    // The two backends have global resources (radio switch and Netplan
    // generation). Serialize mutations and their before/after observations.
    observers: Arc<Mutex<Observers>>,
}

fn now() -> i64 {
    crate::system::unix_time() as i64
}

impl Network {
    pub fn new(pool: &SqlitePool) -> Self {
        Self {
            pool: pool.clone(),
            sampler: Default::default(),
            observers: Default::default(),
        }
    }

    pub async fn overview(&self) -> anyhow::Result<Overview> {
        let sampler = self.sampler.clone();
        tokio::task::spawn_blocking(move || sampler.lock().unwrap().sample()).await?
    }

    pub async fn devices(&self) -> anyhow::Result<Vec<Device>> {
        let mut result = vec![];
        // Bound concurrent helper processes on hosts with multiple radios.
        for names in Host.names().chunks(4) {
            let mut pending = tokio::task::JoinSet::new();
            for name in names {
                let name = name.clone();
                pending.spawn(async move { Host.status(&name).await });
            }
            while let Some(status) = pending.join_next().await {
                let wifi = status?;
                let reconnect = history::load(&self.pool, &wifi.name).await?.policy;
                result.push(Device { wifi, reconnect });
            }
        }
        result.sort_by(|a, b| a.wifi.name.cmp(&b.wifi.name));
        Ok(result)
    }

    pub async fn history(&self, name: Option<&str>, page: u32) -> anyhow::Result<history::History> {
        history::read(&self.pool, name, page, now()).await
    }

    async fn selected(&self, name: &str) -> Outcome<Wifi> {
        if !Host.names().iter().any(|n| n == name) {
            return Err("请重新选择无线网卡");
        }
        let wifi = Host.status(name).await;
        if wifi.issue.is_some() {
            return Err("无线网卡管理服务暂不可用, 请刷新后重试");
        }
        Ok(wifi)
    }

    pub async fn scan(&self, name: &str) -> Outcome<Vec<AccessPoint>> {
        let mut observers = timeout(Duration::from_secs(3), self.observers.lock())
            .await
            .map_err(|_| BUSY)?;
        observers.generation = observers.generation.wrapping_add(1);
        let wifi = self.selected(name).await?;
        if !wifi.enabled || wifi.blocked {
            return Err("请先开启 Wi-Fi");
        }
        timeout(Duration::from_secs(30), Host.scan(&wifi))
            .await
            .map_err(|_| "扫描超时, 请重试")?
            .map(strongest)
    }

    pub async fn configure(&self, name: &str, enabled: bool, minutes: u8) -> Outcome<()> {
        if !(1..=60).contains(&minutes) {
            return Err("检查间隔为 1 至 60 分钟");
        }
        let mut observers = timeout(Duration::from_secs(3), self.observers.lock())
            .await
            .map_err(|_| BUSY)?;
        observers.generation = observers.generation.wrapping_add(1);
        let wifi = self.selected(name).await?;
        let mut state = history::load(&self.pool, name).await.map_err(|_| STORAGE)?;
        state.observe(&wifi);
        state.configure(enabled, minutes, now());
        history::save(&self.pool, name, &state, &[])
            .await
            .map_err(|_| STORAGE)
    }

    pub async fn change(&self, name: &str, action: &Action) -> Outcome<()> {
        // Reject invalid changes before probing a device or recording any events.
        action.validate()?;
        let mut observers = timeout(Duration::from_secs(3), self.observers.lock())
            .await
            .map_err(|_| BUSY)?;
        observers.generation = observers.generation.wrapping_add(1);
        let wifi = self.selected(name).await?;
        let mut devices = vec![wifi];
        if devices[0].backend == Backend::NetworkManager
            && matches!(action, Action::Radio { enabled: false })
        {
            // NetworkManager's global switch can also soft-block radios owned
            // by networkd. Record which of those devices actually turned off.
            for other in Host.names().into_iter().filter(|n| n != name) {
                let card = Host.status(&other).await;
                if card.backend == Backend::NetworkManager
                    || (card.backend == Backend::Netplan && card.enabled)
                {
                    devices.push(card);
                }
            }
        }
        let mut tracked = vec![];
        for card in &devices {
            let observer = observers.cards.entry(card.name.clone()).or_default();
            let state = self.observe(card, observer).await.map_err(|_| STORAGE)?;
            tracked.push(state);
        }
        let result = execute(&devices[0], action).await;
        for (card, state) in devices.iter().zip(tracked) {
            let observer = observers.cards.get_mut(&card.name).unwrap();
            self.record(observer, state, card, action, result, false)
                .await
                .map_err(|_| STORAGE)?;
        }
        result
    }

    async fn observe(&self, wifi: &Wifi, observer: &mut Observation) -> anyhow::Result<State> {
        let mut state = history::load(&self.pool, &wifi.name).await?;
        let before = state.clone();
        state.observe(wifi);
        let events = observer.update(wifi, interfaces::link(&wifi.name), now(), None);
        if state != before || !events.is_empty() {
            history::save(&self.pool, &wifi.name, &state, &events).await?;
        }
        Ok(state)
    }

    async fn record(
        &self,
        observer: &mut Observation,
        mut state: State,
        before: &Wifi,
        action: &Action,
        result: Outcome<()>,
        automatic: bool,
    ) -> anyhow::Result<()> {
        let name = &before.name;
        let after = Host.status(name).await;
        let at = now();
        let reason = match action {
            _ if automatic => "Pug 自动重连",
            Action::Radio { enabled: false } => "手动关闭 Wi-Fi",
            Action::Radio { enabled: true } => "手动开启 Wi-Fi",
            Action::Disconnect => "手动断开",
            Action::Forget { .. } => "手动忘记网络",
            Action::EnableAutoConnect { .. } => "开启系统自动连接",
            _ if before.current.is_some() => "手动切换网络",
            _ => "手动连接",
        };
        let mut events = vec![];
        if after.issue.is_none() {
            state.observe(&after);
            events = observer.update(&after, interfaces::link(name), at, Some(reason));
        }
        if automatic {
            state.attempted(at, result);
        } else if result.is_ok() {
            state.manual(action, before, &after, at);
        }
        if let Err(message) = result {
            let target = match action {
                Action::Connect { ssid, .. } => Some(ssid.as_str()),
                Action::Activate { id } => before
                    .saved
                    .iter()
                    .find(|p| p.id == *id)
                    .map(|p| p.ssid.as_str()),
                _ => None,
            };
            if let Some(ssid) = target {
                events.push(event(at, ssid, "failed", &format!("{reason}, {message}")));
            }
        }
        history::save(&self.pool, name, &state, &events).await
    }
}

async fn execute(wifi: &Wifi, action: &Action) -> Outcome<()> {
    let _guard = crate::cli::lock::maintenance().map_err(|_| "主机正在维护, 请稍后重试")?;
    timeout(Duration::from_secs(90), Host.change(wifi, action))
        .await
        .map_err(|_| "Wi-Fi 操作超时, 请刷新并核对当前状态")?
}
