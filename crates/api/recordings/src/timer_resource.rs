//! The JSON of a live TV timer: its columns, the channel and programme it names, and the dates Jellyfin writes them in.

use std::collections::HashMap;

use laravel::str::Uuid;
use larafin_db::{Channel, Program, Timer};
use larafin_item_resources::{logo_tag, ticks_text};
use larafin_live_tv::{ProgramResource, ProgramView};
use larafin_macros::serialize_extension;
use larafin_scoped::Scope;

/// What a timer response knows beyond the timers: the server, and the channels and programmes they name.
#[derive(Default)]
pub struct TimerView {
    server_id: String,
    channels: HashMap<Uuid, Channel>,
    programs: HashMap<Uuid, Program>,
}

impl TimerView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[serialize_extension(view = TimerView, model = Timer, rename_all = "PascalCase", clone)]
impl TimerResource {
    #[append]
    fn server_id(&self, view: &TimerView) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "Timer"
    }

    #[append]
    fn channel_name(&self, view: &TimerView) -> String {
        view.channels.get(&self.channel_id).map(|c| c.name.clone()).unwrap_or_default()
    }

    #[append]
    fn channel_primary_image_tag(&self, view: &TimerView) -> Option<String> {
        view.channels.get(&self.channel_id)?.logo.as_deref().map(logo_tag)
    }

    #[append]
    fn program_info(&self, view: &TimerView) -> Option<ProgramResource> {
        view.programs.get(&self.program_id?).cloned().map(ProgramResource)
    }

    #[append]
    fn overview(&self, view: &TimerView) -> Option<String> {
        view.programs.get(&self.program_id?)?.overview.clone()
    }

    #[append(rename = "StartDate")]
    fn start_text(&self) -> String {
        ticks_text(&self.start_date)
    }

    #[append(rename = "EndDate")]
    fn end_text(&self) -> String {
        ticks_text(&self.end_date)
    }

    #[append]
    fn run_time_ticks(&self) -> i64 {
        (self.end_date.as_second() - self.start_date.as_second()) * 10_000_000
    }

    #[append]
    fn is_pre_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn is_post_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn service_name(&self) -> &'static str {
        "Emby"
    }

    #[append]
    fn external_id(&self) -> String {
        self.id.simple().to_string()
    }

    #[append]
    fn external_channel_id(&self) -> String {
        self.channel_id.simple().to_string()
    }

    #[append(when)]
    fn external_program_id(&self) -> Option<String> {
        self.program_id.map(|id| id.simple().to_string())
    }

    #[append(when)]
    fn external_series_timer_id(&self) -> Option<String> {
        self.series_timer_id.map(|id| id.simple().to_string())
    }
}

/// The timers' channels and programmes, loaded in one query each, and the programmes' timers that `ProgramView` shows.
pub(crate) async fn timer_view(timers: &[Timer], server_id: &str) -> laravel::Result<(TimerView, ProgramView)> {
    let channel_ids: Vec<Uuid> = timers.iter().map(|t| t.channel_id).collect();
    let program_ids: Vec<Uuid> = timers.iter().filter_map(|t| t.program_id).collect();
    let channels: HashMap<Uuid, Channel> = Channel::query().filter(Channel::id.is_in(channel_ids)).get().await?.into_iter().map(|c| (c.id, c)).collect();
    let programs: HashMap<Uuid, Program> = Program::query().filter(Program::id.is_in(program_ids)).get().await?.into_iter().map(|p| (p.id, p)).collect();
    let names = channels.values().map(|c| (c.id, c.name.clone())).collect();
    let mut program_view = ProgramView { server_id: server_id.to_owned(), channel_names: Some(names), ..Default::default() };
    for t in timers {
        if let Some(p) = t.program_id.and_then(|id| programs.get(&id)) {
            let status = Some(t.status.clone()).filter(|s| s != "Cancelled" && s != "Error");
            program_view.timers.insert(p.id, (Some(t.id.simple().to_string()), t.series_timer_id.map(|s| s.simple().to_string()), status));
        }
    }
    Ok((TimerView { server_id: server_id.to_owned(), channels, programs }, program_view))
}
