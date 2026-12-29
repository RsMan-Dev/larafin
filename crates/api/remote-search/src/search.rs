use laravel::config::Section;
use laravel::prelude::*;
use laravel::validation::Valid;
use serde_json::Value;

use larafin_db::{AdminPolicy, Item, Library, User};
use larafin_ids::parse_id;
use larafin_json::Json;
use larafin_metadata::{RemoteSearchResult, SearchInfo, enabled, tmdb_search};
use larafin_settings::Tmdb;

use crate::audiodb::audiodb_artists;
use crate::kinds::{OMDB, TMDB, kind_name, providers};
use crate::musicbrainz::{musicbrainz_albums, musicbrainz_artists};
use crate::omdb::omdb_search;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
#[derive(Default)]
#[validate(anyone)]
pub struct RemoteSearchQuery {
    search_info: SearchInfo,
    item_id: Option<String>,
    search_provider_name: Option<String>,
    include_disabled_providers: bool,
}

/// The options of the library an item belongs to; `None` when the id names no library item.
async fn library_options(id: Option<&str>) -> laravel::Result<Option<Option<Value>>> {
    let Some(item) = id.and_then(parse_id) else { return Ok(None) };
    let Some(item) = Item::find(item).await? else { return Ok(None) };
    let Some(library) = item.library_id else { return Ok(None) };
    Ok(Some(Library::find(library).await?.and_then(|l| l.options)))
}

/// `POST /Items/RemoteSearch/{kind}`: the matches of each provider the kind has, merged.
pub async fn search(Authenticated(user): Authenticated<User>, Params(kind): Params<String>, tmdb: Section<Tmdb>, Valid(query): Valid<RemoteSearchQuery>) -> laravel::Result<Json<Vec<RemoteSearchResult>>> {
    let kind = kind_name(&kind).or_abort(404)?;
    if matches!(kind, "MusicVideo" | "Book") {
        return Ok(Json(vec![]));
    }
    // As Jellyfin's ItemLookupController, only the person search needs an administrator.
    if kind == "Person" {
        user.authorize(AdminPolicy::manage, ()).await?;
    }
    let info = query.search_info;
    let language = match info.metadata_language.clone().filter(|l| !l.is_empty()) {
        Some(language) => language,
        None => larafin_metadata::language().await?,
    };
    let options = if query.include_disabled_providers { None } else { library_options(query.item_id.as_deref()).await? };
    let wanted = query.search_provider_name.as_deref().filter(|p| !p.is_empty());
    let mut found: Vec<RemoteSearchResult> = vec![];
    for name in providers(kind).iter().copied() {
        if wanted.is_some_and(|w| !w.eq_ignore_ascii_case(name)) {
            continue;
        }
        if let Some(options) = &options
            && !enabled(options.as_ref(), kind, name) {
                continue;
            }
        let list = match name {
            TMDB => tmdb_search(kind, &tmdb, &info, &language).await,
            OMDB => omdb_search(kind, &info).await,
            "MusicBrainz" if kind == "MusicAlbum" => musicbrainz_albums(&info).await,
            "MusicBrainz" => musicbrainz_artists(&info).await,
            _ => audiodb_artists(&info).await,
        };
        match list {
            Ok(mut list) => {
                list.iter_mut().for_each(|r| r.search_provider_name = name.to_owned());
                merge(&mut found, list);
            }
            Err(e) => tracing::warn!(provider = name, error = ?e, "remote search provider skipped"),
        }
    }
    Ok(Json(found))
}

/// A match another provider found for the same item joins the first one that shares an id; else it is added.
fn merge(found: &mut Vec<RemoteSearchResult>, list: Vec<RemoteSearchResult>) {
    for r in list {
        let same = found.iter().position(|f| f.provider_ids.iter().any(|(k, v)| r.provider_ids.get(k).is_some_and(|w| w.eq_ignore_ascii_case(v))));
        match same {
            Some(i) => {
                let f = &mut found[i];
                for (k, v) in r.provider_ids {
                    f.provider_ids.entry(k).or_insert(v);
                }
                if f.image_url.is_none() {
                    f.image_url = r.image_url;
                }
            }
            None => found.push(r),
        }
    }
}
