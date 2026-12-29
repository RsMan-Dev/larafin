//! The owner of a root or extras listing: the user's root id, the visible item behind an id, and an item's theme extras, inherited from its parents.

use laravel::prelude::*;

use larafin_db::{Item, User};
use larafin_ids::parse_id;
use larafin_item_resources::Page;

/// The id of the user's root folder, parent of the libraries.
pub fn root_id() -> String {
    larafin_accounts::hash("root")[..32].to_owned()
}

/// The item, if this user may see it; Jellyfin answers 404 for one hidden by policy or parental rating.
pub async fn visible(user: &User, id: &str) -> laravel::Result<Item> {
    let item = Item::query().with(Item::media).find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    if !crate::api_access::may_see(user, &item).await? {
        return Err(laravel::abort(404));
    }
    Ok(item)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ThemeQuery {
    #[serde(default)]
    inherit_from_parent: bool,
    sort_by: Option<String>,
    sort_order: Option<String>,
}

impl ThemeQuery {
    pub fn inherit_from_parent(&self) -> bool {
        self.inherit_from_parent
    }
}

/// Jellyfin's id of the AggregateFolder root, the top of every item's parents.
pub(crate) const AGGREGATE_ROOT_ID: &str = "f27caa37e5142225cceded48f6553502";

/// The item's extras of one theme type, else with `inherit` those of its nearest parent having some, as
/// `LibraryController.GetThemeSongs`; the owner is where the walk stopped.
/// The items come unloaded: the caller loads their view (`listing::view`) before writing them.
pub async fn theme_page(user: &User, id: &str, extra_type: &str, query: &ThemeQuery, _server_id: &str) -> laravel::Result<Page> {
    let mut owner = visible(user, id).await?;
    let inherit = query.inherit_from_parent();
    loop {
        let base = Item::query().filter(Item::owner_id.eq(owner.id) & Item::extra_type.eq(extra_type) & crate::api_access::visible(user).await?);
        let themes = crate::sorting::order_by_sort(base, query.sort_by.as_deref(), query.sort_order.as_deref(), user).order_by(Item::sort_name).get().await?;
        // shortcut: the walk stops below the library, which never owns extras here.
        let parent = match owner.parent_id {
            Some(parent) if inherit && themes.is_empty() => Item::find(parent).await?,
            _ => None,
        };
        let Some(parent) = parent else {
            // Jellyfin's walk ends on the AggregateFolder root when no ancestor has themes.
            let owner_id = if inherit && themes.is_empty() { AGGREGATE_ROOT_ID.to_owned() } else { owner.id.simple().to_string() };
            return Ok(Page { total_record_count: themes.len() as u64, items: themes, start_index: 0, owner_id: Some(owner_id) });
        };
        owner = parent;
    }
}
