//! Jellyfin's items as ours: the item row with its media and value rows, read from `BaseItems`.

use std::collections::HashSet;
use std::path::Path;

use laravel::db::{self, Values, values};
use laravel::str::Uuid;

use crate::convert::{created, date, instant, list, media_rel, now, secs};
use crate::data::ItemData;
use crate::extras::Extra;
use crate::kinds::{EXTRA_KINDS, EXTRA_TYPES, KINDS, PARENTED};
use crate::libraries::Library;
use larafin_db::{LazyJson, Media};

pub(crate) const BASE_COLUMNS: [&str; 30] = [
    "Id", "Type", "Name", "SortName", "OriginalTitle", "Overview", "Tagline", "Path", "ProductionYear", "PremiereDate", "EndDate",
    "IndexNumber", "ParentIndexNumber", "RunTimeTicks", "CommunityRating", "CriticRating", "OfficialRating", "Size", "Studios", "Tags",
    "ParentId", "SeriesId", "DateCreated", "OwnerId", "ExtraType", "Data", "Artists", "AlbumArtists", "Album", "DateLastRefreshed",
];

#[allow(non_snake_case)]
#[derive(db::FromRow)]
pub(crate) struct Base {
    pub(crate) Id: Uuid,
    pub(crate) r#Type: String,
    pub(crate) Name: Option<String>,
    SortName: Option<String>,
    OriginalTitle: Option<String>,
    Overview: Option<String>,
    Tagline: Option<String>,
    pub(crate) Path: Option<String>,
    ProductionYear: Option<i32>,
    PremiereDate: Option<String>,
    EndDate: Option<String>,
    IndexNumber: Option<i32>,
    ParentIndexNumber: Option<i32>,
    RunTimeTicks: Option<i64>,
    CommunityRating: Option<f64>,
    CriticRating: Option<f64>,
    OfficialRating: Option<String>,
    Size: Option<i64>,
    Studios: Option<String>,
    Tags: Option<String>,
    ParentId: Option<Uuid>,
    SeriesId: Option<Uuid>,
    DateCreated: Option<String>,
    DateLastRefreshed: Option<String>,
    OwnerId: Option<Uuid>,
    ExtraType: Option<i64>,
    pub(crate) Data: Option<String>,
    Artists: Option<String>,
    AlbumArtists: Option<String>,
    Album: Option<String>,
}

pub(crate) struct Item {
    pub(crate) id: Uuid,
    pub(crate) kind: &'static str,
    pub(crate) values: Values,
    pub(crate) media: Option<Media>,
    pub(crate) value_rows: Vec<Values>,
}

pub(crate) fn item(b: Base, libraries: &[Library], x: &Extra, parents: &HashSet<Uuid>) -> Option<Item> {
    let extra_type = b.OwnerId.and(b.ExtraType).and_then(|t| EXTRA_TYPES.get(usize::try_from(t).ok()?)).copied();
    let extra_kinds = extra_type.map_or(&[][..], |_| &EXTRA_KINDS[..]);
    let kind = KINDS.iter().chain(extra_kinds).find(|(suffix, _)| b.r#Type.ends_with(suffix))?.1;
    let path = b.Path.as_deref().and_then(media_rel).map(str::to_owned);
    let library = path.as_deref().and_then(|p| libraries.iter().find(|l| l.paths.iter().any(|lp| Path::new(p).starts_with(lp))));
    let library = if kind == "BoxSet" { libraries.iter().find(|l| l.kind == "boxsets") } else { library };
    let library = library.map(|l| l.id);
    // Artists Jellyfin made from tags live under its metadata folder; our scan names them from the files again.
    if kind == "MusicArtist" && path.is_none() {
        return None;
    }
    let child = matches!(kind, "Season" | "Episode");
    let parent = b.ParentId.filter(|p| PARENTED.contains(&kind) && extra_type.is_none() && parents.contains(p));
    let open_access = kind == "Playlist" && ItemData::parse(b.Data.as_deref()).open_access == Some(true);
    let container = path.as_deref().and_then(|p| Path::new(p).extension()?.to_str()).map(str::to_lowercase);
    let media = matches!(kind, "Movie" | "Episode" | "Trailer" | "Video" | "Audio" | "AudioBook" | "MusicVideo").then(|| Media {
        container,
        streams: x.streams.get(&b.Id).cloned().unwrap_or_default(),
        chapters: x.chapters.get(&b.Id).cloned().unwrap_or_default(),
        ..Default::default()
    });
    let name = b.Name.clone().unwrap_or_default();
    let sort_name = b.SortName.clone().unwrap_or_else(|| name.clone());
    let tags = list(b.Tags);
    let studios = list(b.Studios);
    let value_rows = [("tag", &tags), ("studio", &studios)].into_iter()
        .flat_map(|(kind, list)| list.iter().flatten().map(move |value| values! { item_id: b.Id, kind: kind, value: value.clone() }))
        .collect();
    let values = values! {
        id: b.Id,
        library_id: library,
        parent_id: parent,
        series_id: if child { b.SeriesId } else { None },
        owner_id: extra_type.and(b.OwnerId),
        extra_type: extra_type,
        kind: kind,
        search_name: larafin_db::Item::search_key(&name),
        name: name,
        sort_name: sort_name,
        original_title: b.OriginalTitle,
        original_language: x.languages.get(&b.Id).cloned(),
        lock_data: x.locked.contains(&b.Id),
        locked_fields: x.locked_fields.get(&b.Id).cloned().map(LazyJson::from),
        overview: b.Overview,
        tagline: b.Tagline,
        path: path,
        year: b.ProductionYear,
        premiere_date: b.PremiereDate.as_deref().and_then(date),
        end_date: b.EndDate.as_deref().and_then(date),
        index_number: b.IndexNumber,
        index_number_end: x.airs.get(&b.Id).and_then(|a| a[3]),
        parent_index_number: b.ParentIndexNumber,
        runtime_seconds: b.RunTimeTicks.map(|t| secs(t).round() as i32),
        community_rating: b.CommunityRating,
        critic_rating: b.CriticRating,
        official_rating: b.OfficialRating,
        status: x.statuses.get(&b.Id).cloned(),
        airs_before_season: x.airs.get(&b.Id).and_then(|a| a[0]),
        airs_after_season: x.airs.get(&b.Id).and_then(|a| a[1]),
        airs_before_episode: x.airs.get(&b.Id).and_then(|a| a[2]),
        size: b.Size,
        studios: studios.map(LazyJson::from),
        clean_tags: tags.as_deref().map(larafin_db::Item::clean_tags_of),
        tags: tags.map(LazyJson::from),
        artists: list(b.Artists).map(LazyJson::from),
        album_artist_list: list(b.AlbumArtists).map(LazyJson::from),
        album: b.Album,
        open_access: open_access,
        provider_ids: x.providers.get(&b.Id).cloned().map(LazyJson::from),
        remote_trailers: x.trailers.get(&b.Id).cloned().map(LazyJson::from),
        images: x.images.get(&b.Id).cloned().map(db::Json),
        created_at: created(b.DateCreated.as_deref()),
        refreshed_at: b.DateLastRefreshed.as_deref().and_then(instant),
        updated_at: now(),
    };
    Some(Item { id: b.Id, kind, values, media, value_rows })
}
