//! The named resources Jellyfin lists by name: their base item, what a person view shows, and their keys.

use std::collections::HashSet;

use serde::Serialize;

use larafin_db::Item;
use larafin_ids::parse_id;
use larafin_item_resources::{BaseItem, UserDataResource, extends};

use super::counts::{NameCounts, Tally};

/// A genre, music genre, artist or studio known by name, or a year, as Jellyfin's name resource.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(transform = larafin_item_resources::Kinds("Named"))]
pub struct Named {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<BaseItem<'static>>")]
    pub base: BaseItem<'static>,
    #[serde(flatten)]
    pub counts: NameCounts,
}

impl Named {
    pub fn new(kind: &'static str, id: String, name: &str, server_id: &str, user_data: Option<UserDataResource>) -> Self {
        let base = BaseItem { location_type: Some("FileSystem"), user_data, ..BaseItem::new(kind, id, name.to_owned(), server_id.to_owned(), "Unknown") };
        Named { base, counts: NameCounts::default() }
    }
}

/// What a response shows of its persons: the server, the user's favorites, and whether it shows their user data and counts.
#[derive(Default)]
pub struct PersonView {
    pub server_id: String,
    pub favorites: HashSet<String>,
    pub user_data: bool,
    pub tally: Option<Tally>,
}

impl PersonView {
    pub fn visible(&self, key: &str) -> bool {
        key != "UserData" || self.user_data
    }
}

/// The key Jellyfin gives a person, genre or studio: its kind, then its name without diacritics.
pub fn name_key(kind: &str, name: &str) -> String {
    format!("{kind}-{}", Item::remove_diacritics(name))
}

/// The placeholder user data of a studio or person, keyed as Jellyfin keys them.
pub fn name_user_data(kind: &str, name: &str, id: &str, is_favorite: bool) -> UserDataResource {
    UserDataResource { is_favorite, ..UserDataResource::untouched(name_key(kind, name), parse_id(id).unwrap_or_default()) }
}
