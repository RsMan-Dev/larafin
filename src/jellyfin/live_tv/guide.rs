//! The guide refresh: the channels of every tuner, then the programmes of every listing provider for the channels they match.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::http::client;
use laravel::model::{create, row, update};
use laravel::storage::{self};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use super::m3u::TunerChannel;
use super::xmltv::GuideProgram;
use super::{hdhomerun, m3u, xmltv};
use crate::models::{Channel, ListingProvider, Program, TunerHost};

/// A programme stays in the guide for a day after it ended.
const KEEP_SECONDS: i64 = 86_400;

pub async fn refresh() -> laravel::Result<()> {
    for host in TunerHost::query().get().await? {
        let found = match host.kind.as_str() {
            "hdhomerun" => hdhomerun::lineup(&host.url).await?,
            _ => m3u::parse_m3u(&fetch(&host.url).await?),
        };
        sync_channels(&host, found).await?;
    }
    for mut provider in ListingProvider::query().get().await? {
        let (channels, programs) = xmltv::parse_xmltv(&fetch(&provider.path).await?);
        update!(provider { channels: db::Json(channels) }).await?;
        sync_programs(&programs).await?;
    }
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - KEEP_SECONDS)?;
    Program::query().filter(Program::end_date.lt(cutoff)).delete().await?;
    Ok(())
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
async fn sync_programs(programs: &[GuideProgram]) -> laravel::Result<()> {
    let mut by_channel: HashMap<&str, Vec<&GuideProgram>> = HashMap::new();
    for program in programs {
        by_channel.entry(program.channel.as_str()).or_default().push(program);
    }
    for channel in Channel::query().get().await? {
        let Some(mine) = channel.guide_id.as_deref().or(channel.tvg_id.as_deref()).and_then(|id| by_channel.get(id)) else { continue };
        Program::query().filter(Program::channel_id.eq(channel.id)).delete().await?;
        let rows = mine.iter().map(|p| {
            row!(Program {
                channel_id: channel.id,
                title: p.title.clone(),
                episode_title: p.sub_title.clone(),
                overview: p.desc.clone(),
                start_date: p.start,
                end_date: p.stop,
                categories: db::Json(p.categories.clone()),
                is_movie: p.has(&["movie"]),
                is_series: p.has(&["series", "tv show"]),
                is_news: p.has(&["news"]),
                is_sports: p.has(&["sports", "sport"]),
                is_kids: p.has(&["kids", "children"]),
            })
        });
        Program::insert(rows).await?;
    }
    Ok(())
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
    let bytes = storage::disk("media")?.get(source.trim_start_matches('/')).await?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}
