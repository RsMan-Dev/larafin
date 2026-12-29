//! The guide refresh: the channels of every tuner, then the programmes of every listing provider for the channels they match.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, Values, values};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::storage::{self};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use larafin_m3u::TunerChannel;
use super::schedules_direct::{self, Account};
use super::xmltv::GuideProgram;
use super::{hdhomerun, xmltv};
use crate::models::{Channel, ListingProvider, Program, TunerHost};

/// A programme stays in the guide for a day after it ended.
const KEEP_SECONDS: i64 = 86_400;

pub async fn refresh() -> laravel::Result<()> {
    for host in TunerHost::query().get().await? {
        let found = match host.kind.as_str() {
            "hdhomerun" => hdhomerun::lineup(&host.url, host.import_favorites_only).await?,
            _ => larafin_m3u::parse_m3u(&fetch(&host.url).await?),
        };
        sync_channels(&host, found).await?;
    }
    for mut provider in ListingProvider::query().get().await? {
        let (channels, programs) = if provider.kind == "SchedulesDirect" {
            // A failed account keeps its channels and programmes, as the other providers' failures do not.
            match schedules_direct(&provider).await {
                Ok(found) => found,
                Err(error) => {
                    tracing::warn!(?error, "SchedulesDirect guide skipped");
                    continue;
                }
            }
        } else {
            xmltv::parse_xmltv(&fetch(&provider.path).await?)
        };
        update!(provider { channels: db::Json(channels) }).await?;
        sync_programs(&programs).await?;
    }
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - KEEP_SECONDS)?;
    Program::query().filter(Program::end_date.lt(cutoff)).delete().await?;
    Ok(())
}

/// SchedulesDirect's lineup as the provider's channels, and the programmes of the stations mapped by hand.
async fn schedules_direct(provider: &ListingProvider) -> laravel::Result<(Vec<crate::models::GuideChannel>, Vec<GuideProgram>)> {
    let username = provider.username.clone().unwrap_or_default();
    let password = provider.password.as_ref().map(|p| p.as_str().to_owned()).unwrap_or_default();
    let lineup = provider.listings_id.clone().unwrap_or_default();
    let mut session = schedules_direct::Session::open(Account { username: &username, password: &password, lineup: &lineup }).await?;
    session.check_online().await?;
    let stations = session.stations().await?;
    let mapped: HashSet<String> = Channel::query().get().await?.into_iter().filter_map(|c| c.guide_id).collect();
    let wanted: Vec<String> = stations.iter().map(|s| s.id.clone()).filter(|id| mapped.contains(id)).collect();
    let programs = session.programs(&wanted).await;
    Ok((stations, programs))
}

/// Creates, updates and drops the tuner's channels by stream URL; a mapping set by hand is kept.
async fn sync_channels(host: &TunerHost, found: Vec<TunerChannel>) -> laravel::Result<()> {
    let mut known: HashMap<String, Channel> = Channel::query().filter(Channel::tuner_host_id.eq(host.id)).get().await?.into_iter().map(|c| (c.stream_url.clone(), c)).collect();
    let mut seen = HashSet::new();
    for ch in found.into_iter().filter(|ch| seen.insert(ch.url.clone())) {
        match known.remove(&ch.url) {
            Some(mut channel) => {
                update!(channel { tvg_id: ch.tvg_id, name: ch.name, number: ch.number, logo: ch.logo, group_title: ch.group }).await?;
            }
            None => {
                create!(Channel { tuner_host_id: host.id, stream_url: ch.url, tvg_id: ch.tvg_id, name: ch.name, number: ch.number, logo: ch.logo, group_title: ch.group }).await?;
            }
        }
    }
    let stale: Vec<Uuid> = known.values().map(|c| c.id).collect();
    Channel::destroy(stale).await?;
    Ok(())
}

/// Replaces the programmes of each channel that the guide names: by its mapping, or else by its tuner's guide id.
/// A programme keeps its id while its channel and start stay, so the timers that point at it keep it.
async fn sync_programs(programs: &[GuideProgram]) -> laravel::Result<()> {
    let mut by_channel: HashMap<&str, Vec<&GuideProgram>> = HashMap::new();
    for program in programs {
        by_channel.entry(program.channel.as_str()).or_default().push(program);
    }
    for channel in Channel::query().get().await? {
        let Some(mine) = channel.guide_id.as_deref().or(channel.tvg_id.as_deref()).and_then(|id| by_channel.get(id)) else { continue };
        let starts: Vec<Timestamp> = mine.iter().map(|p| p.start).collect();
        Program::query().filter(Program::channel_id.eq(channel.id) & Program::start_date.is_not_in(&starts)).delete().await?;
        let rows: Vec<Values> = mine.iter().map(|p| program_row(channel.id, p)).collect();
        db::table("programs").upsert(rows, ["channel_id", "start_date"], UPDATED).await?;
    }
    Ok(())
}

const UPDATED: [&str; 22] = [
    "title", "episode_title", "overview", "end_date", "categories", "is_movie", "is_series", "is_news", "is_sports", "is_kids",
    "season_number", "episode_number", "production_year", "is_repeat", "is_live", "is_premiere", "image_url", "official_rating", "community_rating", "thumb_image_url", "backdrop_image_url", "logo_image_url",
];

/// A guide programme, its flags as its provider read them (see `Kinds`).
fn program_row(channel: Uuid, p: &GuideProgram) -> Values {
    values! {
        id: laravel::str::uuid(),
        channel_id: channel,
        title: p.title.clone(),
        overview: p.desc.clone(),
        start_date: p.start,
        end_date: p.stop,
        categories: db::Json(p.categories.clone()),
        is_movie: p.kinds.movie,
        is_series: p.kinds.series,
        episode_title: p.sub_title.clone(),
        is_news: p.kinds.news,
        is_sports: p.kinds.sports,
        is_kids: p.kinds.kids,
        season_number: p.season,
        episode_number: p.episode,
        production_year: p.year,
        is_repeat: p.is_repeat,
        is_live: p.is_live,
        is_premiere: p.is_premiere,
        official_rating: p.rating.clone(),
        community_rating: p.community_rating,
        created_at: laravel::now().timestamp(),
        image_url: p.icon.clone(),
        thumb_image_url: p.thumb.clone(),
        backdrop_image_url: p.backdrop.clone(),
        logo_image_url: p.logo.clone(),
    }
}

/// The path on the media disk of a local guide: the dashboard's file picker names files as `/media/...`, like the library paths.
pub fn media_path(source: &str) -> &str {
    source.strip_prefix("/media/").unwrap_or(source).trim_start_matches('/')
}

/// The text at an http(s) URL, or at a path on the media disk.
pub async fn fetch(source: &str) -> laravel::Result<String> {
    if source.starts_with("http://") || source.starts_with("https://") {
        let response = client::get(source).await.map_err(|_| laravel::abort(502))?;
        if !response.successful() {
            return Err(laravel::abort(502));
        }
        return Ok(response.text().into_owned());
    }
    let bytes = storage::disk("media")?.get(media_path(source)).await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
