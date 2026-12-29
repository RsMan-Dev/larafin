//! The series timer's JSON: its rule's columns and days, the channel it names, and the dates Jellyfin writes them in.

use std::collections::HashMap;

use laravel::str::Uuid;

use crate::series_timer_form::day_pattern;
use larafin_db::{Channel, SeriesTimer};
use larafin_item_resources::ticks_text;
use larafin_macros::serialize_extension;
use larafin_scoped::Scope;

/// What a series timer response knows beyond the rule: the server.
#[derive(Default)]
pub struct SeriesTimerView {
    server_id: String,
    channels: HashMap<Uuid, String>,
}

impl SeriesTimerView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[serialize_extension(view = SeriesTimerView, model = SeriesTimer, rename_all = "PascalCase", clone)]
impl SeriesTimerResource {
    #[append]
    fn server_id(&self, view: &SeriesTimerView) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "SeriesTimer"
    }

    #[append]
    fn service_name(&self) -> &'static str {
        "Emby"
    }

    #[append]
    fn is_pre_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn is_post_padding_required(&self) -> bool {
        false
    }

    #[append(rename = "Days")]
    fn day_names(&self) -> Vec<String> {
        self.days.to_vec()
    }

    #[append]
    fn day_pattern(&self) -> Option<&'static str> {
        day_pattern(&self.days)
    }

    #[append(null, rename = "StartDate")]
    fn start_text(&self) -> Option<String> {
        self.start_date.map(|d| ticks_text(&d))
    }

    #[append(when, rename = "EndDate")]
    fn end_text(&self) -> Option<String> {
        self.end_date.map(|d| ticks_text(&d))
    }

    #[append(when)]
    fn channel_name(&self, view: &SeriesTimerView) -> Option<String> {
        view.channels.get(&self.channel_id?).cloned()
    }

    #[append(when, rename = "ProgramId")]
    fn program_simple_id(&self) -> Option<String> {
        self.program_id.map(|id| id.simple().to_string())
    }

    #[append]
    fn external_id(&self) -> String {
        self.id.simple().to_string()
    }

    #[append]
    fn external_channel_id(&self) -> String {
        self.channel_id.unwrap_or(Uuid::nil()).simple().to_string()
    }

    #[append]
    fn image_tags(&self) -> HashMap<&'static str, String> {
        HashMap::new()
    }
}

/// The series timers' channel names.
pub(crate) async fn series_view(series: &[SeriesTimer], server_id: &str) -> laravel::Result<SeriesTimerView> {
    let ids: Vec<Uuid> = series.iter().filter_map(|s| s.channel_id).collect();
    let channels = Channel::query().filter(Channel::id.is_in(ids)).get().await?.into_iter().map(|c| (c.id, c.name)).collect();
    Ok(SeriesTimerView { server_id: server_id.to_owned(), channels })
}
