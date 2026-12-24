use crate::tasks::schedule;
use anyhow::{Result, bail, ensure};
use serde::Deserialize;
use std::collections::HashSet;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    days: Vec<u8>,
    time: String,
    enabled: bool,
}

// Legacy files use ISO weekdays (Monday = 1, Sunday = 7) and HH:mm.
fn clock(value: &str) -> Result<(u8, u8)> {
    let [h1, h2, b':', m1, m2] = *value.as_bytes() else {
        bail!("Expected a 24-hour HH:mm time");
    };
    ensure!(
        [h1, h2, m1, m2].iter().all(u8::is_ascii_digit),
        "Expected a 24-hour HH:mm time"
    );
    let hour = (h1 - b'0') * 10 + (h2 - b'0');
    let minute = (m1 - b'0') * 10 + (m2 - b'0');
    ensure!(hour < 24 && minute < 60, "Expected a 24-hour HH:mm time");
    Ok((hour, minute))
}

pub(super) fn convert(data: &[u8]) -> Result<Vec<schedule::Plan>> {
    let old: Vec<Plan> = serde_json::from_slice(data)?;
    convert_plans(&old)
}

fn convert_plans(plans: &[Plan]) -> Result<Vec<schedule::Plan>> {
    ensure!(plans.len() <= 32, "Too many schedules");
    let mut occupied = HashSet::new();
    let mut result = Vec::with_capacity(plans.len());
    for plan in plans {
        let (hour, minute) = clock(&plan.time)?;
        ensure!(
            (1..=7).contains(&plan.days.len()),
            "Select at least one weekday"
        );
        let mut days = HashSet::new();
        for day in &plan.days {
            ensure!(
                (1..=7).contains(day) && days.insert(*day),
                "Invalid weekday"
            );
            if plan.enabled {
                ensure!(occupied.insert((*day, &plan.time)), "Duplicate reboot time");
            }
        }

        // Structured weekly tasks use 0 for Sunday. Keep the source ordering.
        let (kind, days) = if plan.days.len() == 7 {
            ("daily", "*".to_owned())
        } else {
            let days = plan
                .days
                .iter()
                .map(|d| (d % 7).to_string())
                .collect::<Vec<_>>();
            ("week", days.join(","))
        };
        result.push(schedule::Plan {
            kind: kind.into(),
            cron: format!("{minute} {hour} * * {days}"),
            enabled: plan.enabled,
        });
    }
    schedule::validate(&result).map_err(anyhow::Error::msg)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sample() -> Plan {
        Plan {
            days: vec![1, 3, 7],
            time: "04:15".into(),
            enabled: true,
        }
    }

    #[test]
    fn validate_all_user_fields_and_overlaps() {
        for value in ["24:00", "2:30", "00:60", "00:00\nX", "aa:bb", "00100"] {
            assert!(
                convert_plans(&[Plan {
                    time: value.into(),
                    ..sample()
                }])
                .is_err()
            );
        }
        for days in [vec![], vec![0], vec![1, 1], vec![8]] {
            assert!(convert_plans(&[Plan { days, ..sample() }]).is_err());
        }
        let second = Plan {
            days: vec![2, 7],
            ..sample()
        };
        assert!(convert_plans(&[sample(), second]).is_err());
        assert!(
            convert_plans(&[
                sample(),
                Plan {
                    enabled: false,
                    ..sample()
                }
            ])
            .is_ok()
        );
        assert!(
            convert_plans(&vec![
                Plan {
                    enabled: false,
                    ..sample()
                };
                33
            ])
            .is_err()
        );
    }
}
