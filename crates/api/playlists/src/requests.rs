//! The query strings and bodies that the playlist requests read.

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistQuery {
    pub(crate) name: Option<String>,
    #[serde(default)]
    pub(crate) ids: String,
    pub(crate) position: Option<i32>,
    pub(crate) user_id: Option<String>,
    pub(crate) expand_folders: Option<bool>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EntryQuery {
    #[serde(default)]
    pub(crate) entry_ids: String,
    pub(crate) user_id: Option<String>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PageQuery {
    #[serde(default)]
    pub(crate) start_index: u64,
    pub(crate) limit: Option<u64>,
    pub(crate) user_id: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PlaylistInput {
    pub(crate) name: Option<String>,
    pub(crate) ids: Option<Vec<String>>,
    pub(crate) users: Option<Vec<ShareInput>>,
    pub(crate) is_public: Option<bool>,
    pub(crate) user_id: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ShareInput {
    pub(crate) user_id: String,
    pub(crate) can_edit: bool,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct EditInput {
    /// Optional in Jellyfin: an empty body gives read access.
    #[serde(default)]
    pub(crate) can_edit: bool,
}
