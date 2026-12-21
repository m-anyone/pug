use super::{Network, execute, now};
use crate::network::{Action, backend::Host, history, interfaces, monitor::Observation};
use tokio::time::{self, Duration};

impl Network {
    pub fn start(self) {
        tokio::spawn(async move {
            let mut interval = time::interval(Duration::from_secs(1));
            interval.set_missed_tick_behavior(time::MissedTickBehavior::Skip);
            let mut tick = 0u32;
            loop {
                interval.tick().await;
                if tick.is_multiple_of(3600)
                    && let Err(err) = history::prune(&self.pool, now()).await
                {
                    tracing::warn!(%err,"Cannot prune Wi-Fi history");
                }
                // Sample the kernel's link counter separately from the user-defined
                // check interval. Backend reads also catch roaming without carrier loss.
                let names = Host.names();
                if let Ok(mut observers) = self.observers.try_lock() {
                    observers.cards.retain(|name, _| names.contains(name));
                }
                for name in names {
                    let generation = {
                        let Ok(observers) = self.observers.try_lock() else {
                            continue;
                        };
                        if !tick.is_multiple_of(5)
                            && observers
                                .cards
                                .get(&name)
                                .is_some_and(|o| o.link == interfaces::link(&name))
                        {
                            continue;
                        }
                        observers.generation
                    };
                    // A slow backend read must leave the controls available.
                    // Discard its snapshot if a user intervened while it ran.
                    let wifi = Host.status(&name).await;
                    let Ok(mut observers) = self.observers.try_lock() else {
                        continue;
                    };
                    if observers.generation != generation {
                        continue;
                    }
                    let observer = observers.cards.entry(name.clone()).or_default();
                    if wifi.issue.is_some() {
                        observer.link = interfaces::link(&name);
                    } else if let Err(err) = self.check(&wifi, observer).await {
                        tracing::warn!(%err,"Cannot update Wi-Fi monitor");
                    }
                }
                tick = tick.wrapping_add(1);
            }
        });
    }

    async fn check(&self, wifi: &super::Wifi, observer: &mut Observation) -> anyhow::Result<()> {
        let mut state = self.observe(wifi, observer).await?;
        let previous = state.policy.last_check;
        let target = state.check(wifi, now());
        if previous != state.policy.last_check {
            history::save(&self.pool, &wifi.name, &state, &[]).await?;
        }
        if let Some(target) = target {
            let action = Action::Activate {
                id: target.id.clone(),
            };
            let result = execute(wifi, &action).await;
            self.record(observer, state, wifi, &action, result, true)
                .await?;
        }
        Ok(())
    }
}
