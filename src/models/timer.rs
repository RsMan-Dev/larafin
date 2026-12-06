use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::User;

/// A slot to record on a channel, from a programme or by hand; `status` is `New`, `InProgress`, `Completed`, `Cancelled` or `Error`.
#[larafin_macros::extend_serialize]
#[model(table = "timers")]
#[serde(rename_all = "PascalCase")]
pub struct Timer {
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub id: Uuid,
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub channel_id: Uuid,
    #[serde(serialize_with = "crate::jellyfin::resources::opt_id", skip_serializing_if = "Option::is_none")]
    pub program_id: Option<Uuid>,
    #[serde(serialize_with = "crate::jellyfin::resources::opt_id", skip_serializing_if = "Option::is_none")]
    pub series_timer_id: Option<Uuid>,
    pub name: String,
    #[serde(skip_serializing)]
    pub start_date: Timestamp,
    #[serde(skip_serializing)]
    pub end_date: Timestamp,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub status: String,
    #[default]
    pub priority: i32,
    #[default]
    pub keep_until: String,
    #[default]
    #[serde(skip_serializing)]
    pub retry_count: i32,
    #[default]
    #[serde(skip_serializing)]
    pub is_manual: bool,
    #[serde(skip_serializing)]
    pub created_at: Timestamp,
    #[serde(skip_serializing)]
    pub updated_at: Timestamp,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct TimerEvent {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    program_id: Option<String>,
}

impl Timer {
    /// `TimerCreated` (with the programme) or `TimerCancelled` for this timer.
    pub async fn announce(&self, kind: &str) -> laravel::Result<()> {
        Self::notify(kind, self.id, self.program_id.filter(|_| kind == "TimerCreated")).await
    }

    /// RecordingNotifier.cs: a timer or series timer event to the sessions of every user with live TV access.
    pub async fn notify(kind: &str, id: Uuid, program_id: Option<Uuid>) -> laravel::Result<()> {
        let program_id = program_id.map(|p| p.simple().to_string());
        for user in User::query().get().await?.iter().filter(|u| crate::jellyfin::resources::policy(u).enable_live_tv_access) {
            crate::jellyfin::socket::send_to_user(user.id, kind, TimerEvent { id: id.simple().to_string(), program_id: program_id.clone() });
        }
        Ok(())
    }
}
