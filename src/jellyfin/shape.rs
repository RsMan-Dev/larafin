//! The properties of an item a request asks for, as Jellyfin's item options: `Fields` and the image and user data switches.

use crate::jellyfin::resources;

/// Every property gated by `Fields`: what Jellyfin's default options give an item detail.
const ALL: &str = "Chapters,MediaStreams,Overview,Taglines,Genres,Tags,Studios,ProviderIds,DateCreated,ParentId,SortName,OriginalTitle,People,Trickplay,PrimaryImageAspectRatio,Width,Height,IsHD,CanDelete,CanDownload,PlayAccess,DisplayPreferencesId,EnableMediaSourceDisplay,Settings,LocalTrailerCount,ChildCount,RecursiveItemCount,ExternalUrls,RemoteTrailers,ProductionLocations,SpecialFeatureCount,Etag,DateLastMediaAdded,SeriesStudio";

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Default)]
pub struct Shape {
    #[serde(default)]
    fields: String,
    enable_images: Option<bool>,
    image_type_limit: Option<usize>,
    #[serde(default)]
    enable_image_types: String,
    enable_user_data: Option<bool>,
    enable_total_record_count: Option<bool>,
    /// `fields` split once: `has` runs about thirty times per item of a listing.
    #[serde(skip)]
    parsed: std::sync::OnceLock<Vec<String>>,
}

impl Shape {
    /// The default options: every gated property, with images, user data and the total.
    pub fn full() -> Self {
        Self { fields: ALL.to_owned(), enable_images: None, image_type_limit: None, enable_image_types: String::new(), enable_user_data: None, enable_total_record_count: None, parsed: Default::default() }
    }

    /// The default options for a listing: `full` plus `MediaSources`, which an item detail adds by itself.
    pub fn full_with_sources() -> Self {
        Self { fields: format!("{ALL},MediaSources"), ..Self::full() }
    }

    /// Whether the client asked for `field` in `Fields` (a comma list, any case).
    pub fn has(&self, field: &str) -> bool {
        let fields = self.parsed.get_or_init(|| resources::csv(&self.fields));
        fields.iter().any(|f| f.eq_ignore_ascii_case(field))
    }

    /// Images per type: 0 without images or outside a non-empty `EnableImageTypes`, else `ImageTypeLimit`.
    pub fn image_limit(&self, kind: &str) -> usize {
        let types = self.enable_image_types.as_str();
        if !self.images() || (!types.is_empty() && !resources::csv(types).iter().any(|t| t.eq_ignore_ascii_case(kind))) {
            return 0;
        }
        self.image_type_limit.unwrap_or(usize::MAX)
    }

    pub fn images(&self) -> bool {
        self.enable_images != Some(false)
    }

    pub fn user_data(&self) -> bool {
        self.enable_user_data != Some(false)
    }

    pub fn total(&self) -> bool {
        self.enable_total_record_count != Some(false)
    }
}

#[cfg(test)]
mod tests {
    use super::Shape;

    fn shape(fields: Option<&str>, images: Option<bool>, limit: Option<usize>, types: Option<&str>) -> Shape {
        Shape { fields: fields.unwrap_or_default().to_owned(), enable_images: images, image_type_limit: limit, enable_image_types: types.unwrap_or_default().to_owned(), enable_user_data: None, enable_total_record_count: None, parsed: Default::default() }
    }

    #[test]
    fn has_reads_the_comma_list_in_any_case() {
        let s = shape(Some("overview, genres"), None, None, None);
        assert!(s.has("Overview") && s.has("Genres") && !s.has("People"));
        assert!(!shape(None, None, None, None).has("Overview"));
        assert!(Shape::full().has("People") && Shape::full().has("Settings"));
        assert!(!Shape::full().has("MediaSources") && Shape::full_with_sources().has("MediaSources"));
    }

    #[test]
    fn image_limit_follows_the_switches() {
        assert_eq!(shape(None, None, None, None).image_limit("Primary"), usize::MAX);
        assert_eq!(shape(None, Some(false), None, None).image_limit("Primary"), 0);
        assert_eq!(shape(None, None, Some(2), Some("Logo,Primary")).image_limit("Primary"), 2);
        assert_eq!(shape(None, None, Some(2), Some("Logo")).image_limit("Backdrop"), 0);
    }
}
