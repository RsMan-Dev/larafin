//! An entry of the `images` column of an item and of `people.images`: a picture on a disk, as stored and as read back.

use laravel::db;
use serde::{Deserialize, Serialize};

use sha2::{Digest, Sha256};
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
        self.tag = Some(Self::tag_of(&self.disk, &self.path, self.modified));
    }

    /// The tag of a picture from its disk, path and modified time: the same key, so the same tag, as a row stamped by `stamp`.
    pub fn tag_of(disk: &str, path: &str, modified: Option<i64>) -> String {
        let mut key = Vec::with_capacity(disk.len() + path.len() + 24);
        // Writing two strings and a number into a Vec cannot fail.
        let _ = serde_json::to_writer(&mut key, disk).and(serde_json::to_writer(&mut key, path)).and(serde_json::to_writer(&mut key, &modified));
        hex::encode(&Sha256::digest(key)[..16])
    }

    /// The tag the API shows: the stored one, else the one computed from the file. Clients cache by it, so it never changes.
    pub fn cache_tag(&self) -> String {
        self.tag.clone().unwrap_or_else(|| Self::tag_of(&self.disk, &self.path, self.modified))
    }
}

#[cfg(test)]
mod tests {
    use super::Image;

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
        assert_eq!(image.tag, Some(Image::tag_of("local", "a/b.jpg", Some(42))));
        image.modified = Some(43);
        image.stamp();
        assert_eq!(image.tag, Some(Image::tag_of("local", "a/b.jpg", Some(43))));
    }

    #[test]
    fn rows_saved_without_tag_read_the_same_tag() {
        let old: Image = serde_json::from_str(r#"{"type":"Primary","disk":"local","path":"a/b.jpg","modified":42}"#).unwrap();
        assert_eq!(old.cache_tag(), Image::tag_of("local", "a/b.jpg", Some(42)));
    }

    #[test]
    fn a_stored_tag_is_shown_as_it_is() {
        let image = Image { tag: Some("stored".to_owned()), disk: "local".into(), path: "a/b.jpg".into(), modified: Some(42), ..Default::default() };
        assert_eq!(image.cache_tag(), "stored");
    }

    #[test]
    fn tags_keep_their_value() {
        let image = Image { disk: "local".into(), path: "a/b.jpg".into(), modified: Some(42), ..Default::default() };
        let old = format!("{}{}{}", serde_json::to_string(&image.disk).unwrap(), serde_json::to_string(&image.path).unwrap(), serde_json::to_string(&image.modified).unwrap());
        assert_eq!(image.cache_tag(), hex::encode(&<sha2::Sha256 as sha2::Digest>::digest(old)[..16]));
    }

    #[test]
    fn a_missing_modified_time_is_part_of_the_tag() {
        assert_ne!(Image::tag_of("local", "a/b.jpg", None), Image::tag_of("local", "a/b.jpg", Some(0)));
    }
}
