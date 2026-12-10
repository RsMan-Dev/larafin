//! An entry of the `images` column of an item and of `people.images`: a picture on a disk, as stored and as read back.

use laravel::db;
use serde::{Deserialize, Serialize};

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
}

impl<'a> From<&'a Image> for ImageRef<'a> {
    fn from(image: &'a Image) -> Self {
        Self { kind: Text::borrowed(&image.kind), disk: Text::borrowed(&image.disk), path: Text::borrowed(&image.path), blurhash: image.blurhash.as_deref().map(Text::borrowed), modified: image.modified }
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
}
