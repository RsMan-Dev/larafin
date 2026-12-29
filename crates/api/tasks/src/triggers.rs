//! The triggers of a task: their types as Jellyfin's TaskTriggerInfo, the list the admin saves for a task, and whether one fires this minute.

use laravel::http::NoContent;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use larafin_db::{AdminPolicy, User};
use larafin_json::Json;
use larafin_preferences::Preferences;

use crate::catalog::{TICKS_PER_SECOND, describe};
use crate::state::{load_state, save_state};

/// Jellyfin's TaskTriggerInfo, built in or saved by the admin; an unknown `Type` or day is refused.
#[derive(Serialize, Deserialize, Clone, schemars::JsonSchema)]
#[serde(tag = "Type", rename_all_fields = "PascalCase")]
pub enum Trigger {
    IntervalTrigger {
        #[serde(default)]
        interval_ticks: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
    DailyTrigger {
        #[serde(default)]
        time_of_day_ticks: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
    WeeklyTrigger {
        #[serde(default)]
        time_of_day_ticks: i64,
        day_of_week: DayOfWeek,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
    StartupTrigger {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, schemars::JsonSchema, laravel::Enum)]
pub enum DayOfWeek {
    Sunday,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
}

/// A trigger as the dashboard sends it (`POST /ScheduledTasks/{id}/Triggers`), flat as Jellyfin's TaskTriggerInfo.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct TriggerInput {
    #[serde(rename = "Type")]
    kind: TriggerKind,
    #[schemars(extend("default" = 0))]
    interval_ticks: Option<i64>,
    #[schemars(extend("default" = 0))]
    time_of_day_ticks: Option<i64>,
    day_of_week: Option<DayOfWeek>,
    max_runtime_ticks: Option<i64>,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema, laravel::Enum)]
#[expect(clippy::enum_variant_names, reason = "Jellyfin's names")]
pub enum TriggerKind {
    IntervalTrigger,
    DailyTrigger,
    WeeklyTrigger,
    StartupTrigger,
}

impl TryFrom<TriggerInput> for Trigger {
    type Error = laravel::Error;

    /// A weekly trigger without its day is refused, as the tagged form refused it.
    fn try_from(t: TriggerInput) -> laravel::Result<Self> {
        let max_runtime_ticks = t.max_runtime_ticks;
        Ok(match t.kind {
            TriggerKind::IntervalTrigger => Self::IntervalTrigger { interval_ticks: t.interval_ticks.unwrap_or(0), max_runtime_ticks },
            TriggerKind::DailyTrigger => Self::DailyTrigger { time_of_day_ticks: t.time_of_day_ticks.unwrap_or(0), max_runtime_ticks },
            TriggerKind::WeeklyTrigger => Self::WeeklyTrigger { time_of_day_ticks: t.time_of_day_ticks.unwrap_or(0), day_of_week: t.day_of_week.or_abort(400)?, max_runtime_ticks },
            TriggerKind::StartupTrigger => Self::StartupTrigger { max_runtime_ticks },
        })
    }
}

/// `POST /ScheduledTasks/{id}/Triggers` with the whole list.
pub async fn triggers(Authenticated(me): Authenticated<User>, Params(id): Params<String>, prefs: Inject<Preferences>, Json(sent): Json<Vec<TriggerInput>>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = describe(&id)?.id;
    let list = sent.into_iter().map(Trigger::try_from).collect::<laravel::Result<Vec<_>>>()?;
    let mut stored = load_state(&prefs).await?;
    stored.triggers.insert(id.to_owned(), list);
    save_state(&stored).await?;
    Ok(NoContent)
}

/// Whether a trigger fires at this minute (server local time): startup ones only at boot, intervals from the last run.
pub fn due(trigger: &Trigger, now: &laravel::time::ZonedDateTime, last_run: Option<i64>, boot: bool) -> bool {
    let minute_of_day = i64::from(now.hour()) * 60 + i64::from(now.minute());
    match *trigger {
        Trigger::StartupTrigger { .. } => boot,
        _ if boot => false,
        Trigger::DailyTrigger { time_of_day_ticks, .. } => minute_of_day == time_of_day_ticks / TICKS_PER_SECOND / 60,
        Trigger::WeeklyTrigger { time_of_day_ticks, day_of_week, .. } => {
            minute_of_day == time_of_day_ticks / TICKS_PER_SECOND / 60 && format!("{day_of_week:?}") == format!("{:?}", now.weekday())
        }
        Trigger::IntervalTrigger { interval_ticks, .. } => {
            let every = (interval_ticks / TICKS_PER_SECOND).max(60);
            last_run.is_none_or(|last| now.timestamp().as_second() - last >= every)
        }
    }
}
