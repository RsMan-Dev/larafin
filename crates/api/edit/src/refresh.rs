use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::{AdminPolicy, Item, User};
use larafin_ids::parse_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RefreshOptions {
    #[serde(default)]
    replace_all_metadata: bool,
    #[serde(default)]
    replace_all_images: bool,
    #[serde(default)]
    metadata_refresh_mode: String,
    #[serde(default)]
    image_refresh_mode: String,
    #[serde(default)]
    regenerate_trickplay: bool,
}

/// Dispatches the refresh of an item, then of each item below it with the same options.
async fn refresh_tree(job: larafin_jobs::RefreshItem) -> laravel::Result<()> {
    let id = job.item_id;
    let below = Item::query().filter(Item::id.ne(id) & (Item::parent_id.eq(id) | Item::series_id.eq(id) | Item::primary_version_id.eq(id))).pluck(Item::id).await?;
    for item_id in std::iter::once(id).chain(below) {
        larafin_jobs::RefreshItem { item_id, ..job }.dispatch().on_queue("high").await?;
    }
    Ok(())
}

/// `POST /items/{id}/refresh`: the files are probed again in the queue, and with `ReplaceAllMetadata` TMDB too.
pub async fn refresh(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(options): Query<RefreshOptions>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let id = item.id;
    // As Jellyfin's `Folder.ValidateChildren`, each item below is refreshed with the same options, in its own job.
    let job = larafin_jobs::RefreshItem { item_id: id, replace_all_metadata: options.replace_all_metadata, replace_all_images: options.replace_all_images, full_refresh: options.metadata_refresh_mode == "FullRefresh" || options.image_refresh_mode == "FullRefresh", regenerate_trickplay: options.regenerate_trickplay, alone: true };
    // Boxed: a sync queue runs the jobs inside this future, which would weigh on the route's stack.
    Box::pin(refresh_tree(job)).await?;
    Ok(NoContent)
}
