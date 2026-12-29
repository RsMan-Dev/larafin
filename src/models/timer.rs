use laravel::event::Event;
use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// A slot to record on a channel, from a programme or by hand; `status` is `New`, `InProgress`, `Completed`, `Cancelled` or `Error`.
#[larafin_macros::extend_serialize]
#[model(table = "timers")]
#[serde(rename_all = "PascalCase")]
pub struct Timer {
    #[serde(serialize_with = "crate::models::wire::id")]
    pub id: Uuid,
    #[serde(serialize_with = "crate::models::wire::id")]
    pub channel_id: Uuid,
    #[serde(serialize_with = "crate::models::wire::opt_id", skip_serializing_if = "Option::is_none")]
    pub program_id: Option<Uuid>,
    #[serde(serialize_with = "crate::models::wire::opt_id", skip_serializing_if = "Option::is_none")]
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

/// A timer or series timer was booked or cancelled. The live TV listener tells the sessions of every user with live TV access.
#[derive(Event)]
pub struct TimerChanged {
    pub kind: String,
    pub id: Uuid,
    pub program_id: Option<Uuid>,
}

impl Timer {
    /// `TimerCreated` (with the programme) or `TimerCancelled` for this timer.
    pub async fn announce(&self, kind: &str) -> laravel::Result<()> {
        Self::notify(kind, self.id, announced_program(kind, self.program_id)).await
    }

    /// RecordingNotifier.cs: a timer or series timer event, sent by the listener of `TimerChanged`.
    pub async fn notify(kind: &str, id: Uuid, program_id: Option<Uuid>) -> laravel::Result<()> {
        TimerChanged { kind: kind.to_owned(), id, program_id }.dispatch().await
    }
}

/// Only a booking names its programme; a cancellation names the timer alone.
fn announced_program(kind: &str, program_id: Option<Uuid>) -> Option<Uuid> {
    program_id.filter(|_| kind == "TimerCreated")
}

#[cfg(test)]
mod tests {
    use super::announced_program;
    use laravel::str::Uuid;

    #[test]
    fn a_booking_names_its_programme() {
        let program = Uuid::from_u128(7);
        assert_eq!(announced_program("TimerCreated", Some(program)), Some(program));
    }

    #[test]
    fn a_cancellation_names_no_programme() {
        assert_eq!(announced_program("TimerCancelled", Some(Uuid::from_u128(7))), None);
    }

    #[test]
    fn a_timer_without_programme_names_none() {
        assert_eq!(announced_program("TimerCreated", None), None);
    }
}
