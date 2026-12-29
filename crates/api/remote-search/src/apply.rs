use std::collections::BTreeMap;

use laravel::config::Section;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;

use larafin_defaults::defaults;
use larafin_db::{AdminPolicy, Item, LazyJson, User};
use larafin_ids::parse_id;
use larafin_metadata::RemoteSearchResult;
use larafin_settings::Tmdb;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApplyOptions {
    #[serde(default = "defaults::yes")]
    replace_all_images: bool,
}

/// `POST /Items/RemoteSearch/Apply/{id}`: the chosen match's ids replace the item's, then its metadata is refreshed.
pub async fn apply(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(options): Query<ApplyOptions>, tmdb: Section<Tmdb>, Valid(chosen): Valid<RemoteSearchResult>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let mut item = Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let ids: BTreeMap<String, String> = chosen.provider_ids.into_iter().filter(|(k, v)| !k.is_empty() && !k.contains('=') && !v.trim().is_empty()).map(|(k, v)| (k, v.trim().to_owned())).collect();
    item.update().provider_ids(Some(LazyJson::from(ids.clone()))).await?;
    if item.lock_data {
        return Ok(NoContent);
    }
    let language = larafin_metadata::language().await?;
    let replace = options.replace_all_images;
    if matches!(item.kind.as_str(), "MusicArtist" | "MusicAlbum") {
        larafin_metadata::refresh(item, &language, true, replace).await
    } else {
        match larafin_metadata::path(&item.kind) {
            Some(path) => match larafin_metadata::tmdb_id_of(&tmdb, path, Some(&ids)).await? {
                Some(tmdb_id) => larafin_metadata::apply_details(&mut item, &tmdb, path, &tmdb_id, language, replace, false).await,
                None => Ok(()),
            },
            None => Ok(()),
        }
    }?;
    Ok(NoContent)
}
