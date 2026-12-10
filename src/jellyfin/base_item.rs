//! Jellyfin's items inherit from `BaseItem`: what every item of the API has, which a library item, a folder, a name,
//! a person, a channel and a program extend, each through a `#[serde(flatten)]` base described by `extends`.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::{self, Display};

use schemars::transform::Transform;
use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Serialize, Serializer};

use laravel::str::Uuid;

use crate::jellyfin::resources::UserDataResource;
use crate::models::Text;

/// An id as Jellyfin writes it: a UUID in its simple form, written without a `String`, or any other text.
pub enum Id<'a> {
    Uuid(Uuid),
    Text(Cow<'a, str>),
}

impl Serialize for Id<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Id::Uuid(id) => serializer.collect_str(&id.simple()),
            Id::Text(text) => serializer.serialize_str(text),
        }
    }
}

impl JsonSchema for Id<'_> {
    fn schema_name() -> Cow<'static, str> {
        String::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        String::json_schema(generator)
    }
}

impl Display for Id<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Id::Uuid(id) => write!(f, "{}", id.simple()),
            Id::Text(text) => f.write_str(text),
        }
    }
}

impl From<Uuid> for Id<'_> {
    fn from(id: Uuid) -> Self {
        Id::Uuid(id)
    }
}

impl<'a> From<&'a str> for Id<'a> {
    fn from(text: &'a str) -> Self {
        Id::Text(Cow::Borrowed(text))
    }
}

impl From<String> for Id<'_> {
    fn from(text: String) -> Self {
        Id::Text(Cow::Owned(text))
    }
}

/// The fields Jellyfin's `BaseItemDto` gives every item; each schema that extends it names its `Type`s through `Kinds`.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct BaseItem<'a> {
    pub id: Id<'a>,
    pub name: Cow<'a, str>,
    pub server_id: Cow<'a, str>,
    #[serde(rename = "Type")]
    pub kind: Cow<'a, str>,
    pub channel_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location_type: Option<&'static str>,
    pub media_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_tags: Option<BTreeMap<Text<'a>, String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backdrop_image_tags: Option<Vec<String>>,
    pub image_blur_hashes: BTreeMap<Text<'a>, BTreeMap<String, Text<'a>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_data: Option<UserDataResource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_count: Option<u64>,
}

impl<'a> BaseItem<'a> {
    /// An item of that kind with no image, user data or count yet.
    pub fn new(kind: impl Into<Cow<'a, str>>, id: impl Into<Id<'a>>, name: impl Into<Cow<'a, str>>, server_id: impl Into<Cow<'a, str>>, media_type: &'static str) -> Self {
        BaseItem { id: id.into(), name: name.into(), server_id: server_id.into(), kind: kind.into(), channel_id: None, location_type: None, media_type,
            image_tags: Some(BTreeMap::new()), backdrop_image_tags: Some(Vec::new()), image_blur_hashes: BTreeMap::new(), user_data: None, child_count: None }
    }
}

/// Each schema that extends `BaseItem`, with the `Type`s it is written for.
const KINDS: [(&str, &[&str]); 6] = [
    ("Item", &["Movie", "Series", "Season", "Episode", "Audio", "AudioBook", "MusicAlbum", "MusicArtist", "MusicVideo", "Video", "Book", "Photo",
        "PhotoAlbum", "BoxSet", "Playlist", "Trailer", "Recording"]),
    ("View", &["CollectionFolder", "UserView", "Folder", "ManualPlaylistsFolder", "UserRootFolder"]),
    ("Named", &["Genre", "MusicGenre", "Studio", "Year"]),
    ("Person", &["Person"]),
    ("Channel", &["TvChannel"]),
    ("Program", &["Program"]),
];

/// Gives a schema that extends `BaseItem` the `Type`s it is written for, as an enum of its own: a schema extending it in
/// turn (`ItemDetail` over `Item`) keeps them, where a discriminator on `BaseItem` would name it after itself in generators.
pub struct Kinds(pub &'static str);

impl Transform for Kinds {
    fn transform(&mut self, schema: &mut Schema) {
        let kinds = KINDS.iter().find(|(name, _)| *name == self.0).map(|(_, kinds)| *kinds).expect("a schema that extends BaseItem");
        let kind = json_schema!({ "type": "string", "enum": kinds });
        if let Some(properties) = schema.get_mut("properties").and_then(|p| p.as_object_mut()) {
            properties.insert("Type".into(), kind.to_value());
        }
        if let Some(required) = schema.get_mut("required").and_then(|r| r.as_array_mut()) {
            required.retain(|r| r != "Type");
            required.push("Type".into());
        } else {
            schema.insert("required".into(), vec!["Type"].into());
        }
    }
}

/// The schema of a type that extends `T` through a flattened field: OpenAPI's inheritance, `allOf` the schema of `T`.
pub fn extends<T: JsonSchema>(generator: &mut SchemaGenerator) -> Schema {
    json_schema!({ "allOf": [generator.subschema_for::<T>()] })
}
