//! A folder as Jellyfin writes it in full: a library, the user's root or playlists folder, a library's physical folder.
use std::collections::HashMap;

use serde::Serialize;

use larafin_db::{Library, Trailer};
use larafin_ids::parse_id;
use larafin_item_resources::{BaseItem, Shape, extends};

/// A folder as Jellyfin writes it in full: a library, the user's root or playlists folder, a library's physical folder.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[schemars(transform = larafin_item_resources::Kinds("View"))]
pub struct View {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<BaseItem<'static>>")]
    pub base: BaseItem<'static>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub etag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection_type: Option<String>,
    pub is_folder: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<Option<String>>, // Some(None): the root, whose empty parent Guid Jellyfin writes as null
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_created: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date_last_media_added: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_preferences_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chapters: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_delete: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub can_download: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_media_source_display: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_access: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_trailer_count: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special_feature_count: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_data: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locked_fields: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_urls: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genres: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub genre_items: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub people: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_trailers: Option<Vec<Trailer>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studios: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub taglines: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tags: Option<[&'static str; 0]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider_ids: Option<HashMap<&'static str, String>>,
}

impl View {
    /// `/Library/MediaFolders` has no user: no user data, play access nor child count.
    pub fn without_user(self) -> Self {
        let base = BaseItem { user_data: None, child_count: None, ..self.base };
        Self { base, play_access: None, date_last_media_added: None, ..self }
    }

    /// What `Fields` asks for, as Jellyfin gates a folder's properties; the others are left out.
    pub fn shaped(self, shape: &Shape) -> Self {
        let has = |field: &str| shape.has(field);
        let mut view = self;
        view.etag = view.etag.filter(|_| has("Etag"));
        view.date_created = view.date_created.filter(|_| has("DateCreated"));
        view.date_last_media_added = view.date_last_media_added.filter(|_| has("DateLastMediaAdded"));
        view.chapters = view.chapters.filter(|_| has("Chapters"));
        view.sort_name = view.sort_name.filter(|_| has("SortName"));
        view.display_preferences_id = view.display_preferences_id.filter(|_| has("DisplayPreferencesId"));
        view.base.child_count = view.base.child_count.filter(|_| has("ChildCount"));
        view.can_delete = view.can_delete.filter(|_| has("CanDelete"));
        view.can_download = view.can_download.filter(|_| has("CanDownload"));
        view.enable_media_source_display = view.enable_media_source_display.filter(|_| has("EnableMediaSourceDisplay"));
        view.play_access = view.play_access.filter(|_| has("PlayAccess"));
        view.parent_id = view.parent_id.filter(|_| has("ParentId"));
        view.local_trailer_count = view.local_trailer_count.filter(|_| has("LocalTrailerCount"));
        view.special_feature_count = view.special_feature_count.filter(|_| has("SpecialFeatureCount"));
        (view.lock_data, view.locked_fields) = (view.lock_data.filter(|_| has("Settings")), view.locked_fields.filter(|_| has("Settings")));
        view.external_urls = view.external_urls.filter(|_| has("ExternalUrls"));
        (view.genres, view.genre_items) = (view.genres.filter(|_| has("Genres")), view.genre_items.filter(|_| has("Genres")));
        view.people = view.people.filter(|_| has("People"));
        view.remote_trailers = view.remote_trailers.filter(|_| has("RemoteTrailers"));
        view.studios = view.studios.filter(|_| has("Studios"));
        view.taglines = view.taglines.filter(|_| has("Taglines"));
        view.tags = view.tags.filter(|_| has("Tags"));
        view.provider_ids = view.provider_ids.filter(|_| has("ProviderIds"));
        view
    }
}

/// A library as Jellyfin's `CollectionFolder`, under the user's root.
pub fn view(library: &Library, children: i64, server_id: &str, rules: &larafin_db::SortRules) -> View {
    let folder = folder(library.id.simple().to_string(), &library.name, "CollectionFolder", Some(library.kind.as_str()).filter(|k| !k.is_empty()), library.created_at.to_string(), children, server_id, rules);
    View { parent_id: Some(Some(crate::extras::root_id())), etag: Some(larafin_db::name_id::etag(&library.updated_at.to_string())), ..folder }
}

/// The physical folder of a library path, as Jellyfin's `Folder` an item's `ParentId` names.
pub fn physical_folder(library: &Library, path: &str, children: i64, server_id: &str, rules: &larafin_db::SortRules) -> View {
    let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
    let folder = folder(larafin_db::name_id::folder_id(path).simple().to_string(), name, "Folder", None, library.created_at.to_string(), children, server_id, rules);
    View { etag: Some(larafin_db::name_id::etag(&library.updated_at.to_string())), ..folder }
}

/// A folder of the user's root: a library, the playlists folder, or the root itself.
#[allow(clippy::too_many_arguments)]
pub fn folder(id: String, name: &str, kind: &'static str, collection_type: Option<&str>, created_at: String, children: i64, server_id: &str, rules: &larafin_db::SortRules) -> View {
    let user_data = larafin_item_resources::UserDataResource::untouched(id.clone(), parse_id(&id).unwrap_or_default());
    let base = BaseItem { location_type: Some("FileSystem"), user_data: Some(user_data), child_count: Some(children.max(0) as u64),
        ..BaseItem::new(kind, id.clone(), name.to_owned(), server_id.to_owned(), "Unknown") };
    View {
        base,
        date_created: Some(created_at),
        date_last_media_added: Some(larafin_ids::NEVER),
        sort_name: Some(rules.key(name)),
        display_preferences_id: Some(id.clone()),
        chapters: Some([]),
        can_delete: Some(false),
        can_download: Some(false),
        enable_media_source_display: Some(true),
        play_access: Some("Full"),
        local_trailer_count: Some(0),
        special_feature_count: Some(0),
        etag: Some(larafin_db::name_id::etag(&id)),
        collection_type: collection_type.map(str::to_owned),
        is_folder: true,
        parent_id: None,
        lock_data: Some(false),
        locked_fields: Some([]),
        external_urls: Some([]),
        genres: Some([]),
        genre_items: Some([]),
        people: Some([]),
        remote_trailers: Some(Vec::new()),
        studios: Some([]),
        taglines: Some([]),
        tags: Some([]),
        provider_ids: Some(HashMap::new()),
    }
}
