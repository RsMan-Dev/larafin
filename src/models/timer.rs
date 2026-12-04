use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::User;

/// A slot to record on a channel, from a programme or by hand; `status` is `New`, `InProgress`, `Completed`, `Cancelled` or `Error`.
#[model(table = "timers")]
pub struct Timer {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub program_id: Option<Uuid>,
    pub series_timer_id: Option<Uuid>,
    pub name: String,
    pub start_date: Timestamp,
    pub end_date: Timestamp,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub status: String,
    #[default]
    pub priority: i32,
    #[default]
    pub keep_until: String,
    #[default]
    pub retry_count: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Serialize)]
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
