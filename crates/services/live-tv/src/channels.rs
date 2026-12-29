//! The channels a Live TV response lists or shows, in Jellyfin's order, with the programmes on air and the favorites of the user.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use laravel::prelude::*;
use laravel::str::Uuid;

use crate::resources::ChannelResource;
use crate::views::{ChannelView, ProgramView};
use larafin_defaults::defaults;
use larafin_db::{AdminPolicy, Channel, ChannelRating, NameFavorite, Program, User};
use larafin_item_resources::Page;
use larafin_scoped::Scoped;

pub fn uuid(id: Option<&str>) -> laravel::Result<Uuid> {
    id.and_then(larafin_ids::parse_id).or_abort(404)
}

/// The channels as `/live_tv/channels` and `/items?IncludeItemTypes=TvChannel` list them, after the live TV access check.
pub async fn channel_page(me: &User, start_index: u64, limit: Option<u64>, q: &ChannelQuery, airing: bool, server_id: &str) -> laravel::Result<Scoped<(ProgramView, ChannelView), Page<ChannelResource>>> {
    let favorites = favorites(me).await?;
    let mut channels = Channel::query().get().await?;
    if let Some(wanted) = q.is_favorite {
        channels.retain(|c| favorites.contains(&c.id.simple().to_string()) == wanted);
    }
    // Jellyfin 12.4 filters on IsLiked only: isDisliked reaches its query but never the channel list.
    if let Some(wanted) = q.is_liked {
        let liked: HashSet<String> = ChannelRating::query().filter(ChannelRating::user_id.eq(me.id) & ChannelRating::likes.eq(true)).pluck(ChannelRating::channel_id).await?.into_iter().collect();
        channels.retain(|c| liked.contains(&c.id.simple().to_string()) == wanted);
    }
    // Channels carry no movie, series, news, sports or kids tag, as in Jellyfin: asking for one of them finds none.
    if [q.is_movie, q.is_series, q.is_news, q.is_sports, q.is_kids].contains(&Some(true)) {
        channels.clear();
    }
    order_channels(&mut channels, &favorites, q);
    let total_record_count = channels.len() as u64;
    let page: Vec<Channel> = channels.into_iter().skip(start_index as usize).take(limit.map_or(usize::MAX, |l| l as usize)).collect();
    paged(page, total_record_count, start_index, me, server_id, airing).await
}

/// LiveTvManager.cs:137-149: the favorites first when asked, the sort fields, then the number and name.
fn order_channels(channels: &mut [Channel], favorites: &HashSet<String>, q: &ChannelQuery) {
    let favorite = |c: &Channel| favorites.contains(&c.id.simple().to_string());
    let desc = q.sort_order.as_deref() == Some("Descending");
    let fields = larafin_media_source::csv(&q.sort_by);
    channels.sort_by(|a, b| {
        let by_favorite = if q.enable_favorite_sorting { favorite(b).cmp(&favorite(a)) } else { Ordering::Equal };
        let by_fields = fields.iter().fold(Ordering::Equal, |acc, field| acc.then_with(|| if desc { channel_field(field, b, a) } else { channel_field(field, a, b) }));
        by_favorite.then(by_fields).then_with(|| sort_name(a).cmp(&sort_name(b)))
    });
}

/// One `SortBy` field of a channel; the fields a channel has no value for order nothing.
fn channel_field(field: &str, a: &Channel, b: &Channel) -> Ordering {
    match field {
        "DateCreated" => a.created_at.cmp(&b.created_at),
        "SortName" | "Name" => sort_name(a).cmp(&sort_name(b)),
        _ => Ordering::Equal,
    }
}

/// A page of channels with their programmes on air when `airing`, as `/live_tv/channels` and a query of items by ids answer it.
pub async fn paged(page: Vec<Channel>, total_record_count: u64, start_index: u64, me: &User, server_id: &str, airing: bool) -> laravel::Result<Scoped<(ProgramView, ChannelView), Page<ChannelResource>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut view = channel_view(&page, server_id, Some(me)).await?;
    if !airing {
        view.airing.clear();
    }
    let programs = ProgramView::of(server_id, view.airing.values(), true).await?;
    Ok(Scoped((programs, view), Page { items: page.into_iter().map(ChannelResource).collect(), total_record_count, start_index, owner_id: None }))
}

/// LiveTvChannel.cs:108-116: channels without a number first, then by number, then by name.
pub(crate) fn sort_name(channel: &Channel) -> String {
    match channel.number.as_deref().and_then(|n| n.parse::<f64>().ok()) {
        Some(n) => format!("{n:016.5}-{}", channel.name),
        None => format!("{}-{}", channel.number.as_deref().unwrap_or_default(), channel.name),
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Default)]
pub struct ChannelQuery {
    is_favorite: Option<bool>,
    is_liked: Option<bool>,
    is_movie: Option<bool>,
    is_series: Option<bool>,
    is_news: Option<bool>,
    is_kids: Option<bool>,
    is_sports: Option<bool>,
    #[serde(default)]
    sort_by: String,
    sort_order: Option<String>,
    #[serde(default)]
    enable_favorite_sorting: bool,
    #[serde(default = "defaults::yes")]
    pub add_current_program: bool,
}

/// One channel with its programme on air, as `/live_tv/channels/{id}` and `/items/{id}` answer it.
pub async fn one(channel: Channel, me: &User, server_id: &str) -> laravel::Result<Scoped<(ProgramView, ChannelView), ChannelResource>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let view = ChannelView { detail: true, ..channel_view(std::slice::from_ref(&channel), server_id, Some(me)).await? };
    let programs = ProgramView::of(server_id, view.airing.values(), true).await?;
    Ok(Scoped((programs, view), ChannelResource(channel)))
}

pub async fn find_channel(id: &str) -> laravel::Result<Option<Channel>> {
    match larafin_ids::parse_id(id) {
        Some(id) => Channel::find(id).await,
        None => Ok(None),
    }
}

/// The channel ids the user marked favorite: a channel has no item row, so its favorite is a `name_favorites` row.
pub async fn favorites(user: &User) -> laravel::Result<HashSet<String>> {
    Ok(NameFavorite::query().filter(NameFavorite::user_id.eq(user.id)).pluck(NameFavorite::name_id).await?.into_iter().collect())
}

/// The programmes on air now and the favorites of `user`, for a page of channels.
/// Channels with the programme on air now, in one query.
async fn channel_view(channels: &[Channel], server_id: &str, user: Option<&User>) -> laravel::Result<ChannelView> {
    if channels.is_empty() {
        return Ok(ChannelView::default());
    }
    let (favorites, likes) = match user {
        Some(user) => {
            let likes = ChannelRating::query().filter(ChannelRating::user_id.eq(user.id)).get().await?.into_iter().map(|r| (r.channel_id, r.likes)).collect();
            (Some(favorites(user).await?), likes)
        }
        None => (None, HashMap::new()),
    };
    let ids: Vec<Uuid> = channels.iter().map(|c| c.id).collect();
    let now = laravel::now().timestamp();
    let airing: HashMap<Uuid, Program> = Program::query()
        .filter(Program::channel_id.is_in(&ids) & Program::start_date.le(now) & Program::end_date.gt(now))
        .get()
        .await?
        .into_iter()
        .map(|p| (p.channel_id, p))
        .collect();
    Ok(ChannelView { server_id: server_id.to_owned(), favorites, likes, airing, detail: false })
}
