use laravel::prelude::*;

use larafin_db::{AdminPolicy, Item, User};
use larafin_ids::parse_id;
use larafin_json::Json;
use larafin_metadata::{ExternalIdInfo, infos};

pub(crate) async fn by_id(id: &str) -> laravel::Result<Item> {
    Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)
}

pub(crate) async fn visible_by_id(id: &str, user: &User) -> laravel::Result<Item> {
    larafin_item_query::find_visible(parse_id(id).or_abort(404)?, user).await?.or_abort(404)
}

/// `GET /items/{id}/external_id_infos`
pub async fn external_ids(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<ExternalIdInfo>>> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(infos(&by_id(&id).await?.kind)))
}
