use laravel::prelude::*;

use larafin_accounts::UserChoice;
use larafin_db::User;
use larafin_item_resources::{ItemResource, Page};
use larafin_json::Json;

/// Media segments, intros and channels: an empty page.
pub async fn empty_page(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Page<ItemResource>>> {
    choice.user(me).await?;
    Ok(Json(Page { items: Vec::new(), total_record_count: 0, start_index: 0, owner_id: None }))
}

/// Special features and local trailers: an empty array.
pub async fn empty_list() -> Json<Vec<String>> {
    Json(Vec::new())
}
