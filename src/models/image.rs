//! An entry of the `images` column of an item and of `people.images`: a picture on a disk, as stored and as read back.

use laravel::db;
use serde::{Deserialize, Serialize};

use crate::jellyfin::resources::tag_of;
use crate::models::Text;

/// The fields a response reads of an `Image`, borrowed from the stored `images` text.
#[derive(Deserialize)]
pub struct ImageRef<'a> {
    #[serde(rename = "type", borrow)]
    pub kind: Text<'a>,
    #[serde(borrow)]
    pub disk: Text<'a>,
    #[serde(borrow)]
    pub path: Text<'a>,
    #[serde(borrow, default)]
    pub blurhash: Option<Text<'a>>,
    #[serde(default)]
    pub modified: Option<i64>,
    #[serde(borrow, default)]
    pub tag: Option<Text<'a>>,
}

impl<'a> From<&'a Image> for ImageRef<'a> {
    fn from(image: &'a Image) -> Self {
        Self { kind: Text::borrowed(&image.kind), disk: Text::borrowed(&image.disk), path: Text::borrowed(&image.path), blurhash: image.blurhash.as_deref().map(Text::borrowed), modified: image.modified, tag: image.tag.as_deref().map(Text::borrowed) }
    }
}

/// A picture at `path` on `disk`; `modified` (epoch seconds) changes with the file, so clients cache it by its tag.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, db::Json, schemars::JsonSchema)]
pub struct Image {
    #[serde(rename = "type")]
    pub kind: String,
    pub disk: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blurhash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified: Option<i64>,
    /// `tag_of` the disk, path and modified time, set by `stamp`; rows saved before tags were stored have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// A frame of the video itself, made for want of a picture: a provider's picture replaces it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub extracted: bool,
}

impl Image {
    /// Sets the tag from the disk, path and modified time: call it wherever one of them is set.
    pub fn stamp(&mut self) {
        self.tag = Some(tag_of(&self.disk, &self.path, self.modified));
    }
}

#[cfg(test)]
mod tests {
    use super::Image;
    use crate::jellyfin::resources::{image_tag, tag_of};

    #[test]
    fn stored_images_read_back_unchanged() {
        let stored = r#"[{"type":"Primary","disk":"local","path":"images/uploads/a-Primary-1.png","width":40,"height":20,"modified":1700000000},{"type":"Backdrop","disk":"jellyfin","path":"metadata/b.jpg","blurhash":"LKO2?U%2Tw=w]~RBVZRi","width":1920,"height":1080,"modified":1700000001}]"#;
        let images: Vec<Image> = serde_json::from_str(stored).unwrap();
        assert_eq!(serde_json::to_string(&images).unwrap(), stored);
    }

    #[test]
    fn stamped_tag_follows_the_file() {
        let mut image = Image { disk: "local".into(), path: "a/b.jpg".into(), modified: Some(42), ..Default::default() };
        image.stamp();
        assert_eq!(image.tag, Some(tag_of("local", "a/b.jpg", Some(42))));
        image.modified = Some(43);
        image.stamp();
        assert_eq!(image.tag, Some(tag_of("local", "a/b.jpg", Some(43))));
    }

    #[test]
    fn rows_saved_without_tag_read_the_same_tag() {
        let old: Image = serde_json::from_str(r#"{"type":"Primary","disk":"local","path":"a/b.jpg","modified":42}"#).unwrap();
        assert_eq!(image_tag(&old), tag_of("local", "a/b.jpg", Some(42)));
    }
}
