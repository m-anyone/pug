use serde::{Deserialize, Serialize};

use super::{Error, Plan, Result, Tasks, schedule};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Action {
    Reboot,
}

#[derive(Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Definition {
    pub name: String,
    // Script definitions keep their original wire and storage format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Action>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub interpreter: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub timeout: i64,
    #[serde(default)]
    pub plans: Vec<Plan>,
}

fn is_zero(timeout: &i64) -> bool {
    *timeout == 0
}

impl Definition {
    pub(crate) fn reboot(name: String, plans: Vec<Plan>) -> Self {
        Self {
            name,
            action: Some(Action::Reboot),
            plans,
            ..Self::default()
        }
    }

    // Also check restored presets before dispatch. The privileged action
    // accepts only its fixed identifier, a display name and a schedule.
    pub(super) fn validate_preset(&self) -> Result<()> {
        if self.action != Some(Action::Reboot)
            || !self.code.is_empty()
            || !self.interpreter.is_empty()
            || !self.user.is_empty()
            || self.timeout != 0
        {
            return Err(Error::Invalid("重启预设仅接受任务名称和运行计划"));
        }
        Ok(())
    }
}

impl Tasks {
    pub(super) fn validate(&self, task: &Definition) -> Result<()> {
        if task.name.trim().is_empty()
            || task.name.chars().count() > 64
            || task.name.contains(char::is_control)
        {
            return Err(Error::Invalid("请填写 1 到 64 个字符的任务名称"));
        }
        if task.action.is_some() {
            task.validate_preset()?;
        } else {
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
        }
        schedule::validate(&task.plans).map_err(Error::Invalid)
    }
}
