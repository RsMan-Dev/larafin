//! The `tasks` section of the preferences: when each task last ran, the triggers the admin saved, and when an interval task that never ran starts first.

use std::collections::BTreeMap;

use larafin_preferences::Preferences;
use serde::{Deserialize, Serialize};

use crate::triggers::Trigger;

/// The `tasks` section: when each task last ran, and the triggers the admin saved for it.
#[derive(Serialize, Deserialize, Default, schemars::JsonSchema)]
pub(crate) struct TaskState {
    #[serde(default)]
    pub(crate) last_run: BTreeMap<String, i64>,
    /// When a task on an interval that never ran starts first.
    #[serde(default)]
    pub(crate) first_run: BTreeMap<String, i64>,
    #[serde(default)]
    pub(crate) triggers: BTreeMap<String, Vec<Trigger>>,
}

pub(crate) async fn load_state(prefs: &Preferences) -> laravel::Result<TaskState> {
    Ok(serde_json::from_value(prefs.section("tasks").await?)?)
}

pub(crate) async fn save_state(state: &TaskState) -> laravel::Result<()> {
    laravel::resolve::<Preferences>().await?.save("tasks", &serde_json::to_value(state)?).await
}
