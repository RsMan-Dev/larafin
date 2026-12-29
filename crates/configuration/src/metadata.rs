use serde::Serialize;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MetadataOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub item_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_metadata_savers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_metadata_reader_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_metadata_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata_fetcher_order: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_image_fetchers: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_fetcher_order: Option<Vec<String>>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MetadataConfiguration {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub use_file_creation_time_for_date_added: Option<bool>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct XbmcMetadataOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub release_date_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_image_paths_in_nfo: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_path_substitution: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_extra_thumbs_duplication: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metadata_options_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&MetadataOptions::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn metadata_configuration_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&MetadataConfiguration::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn xbmc_metadata_options_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&XbmcMetadataOptions::default()).unwrap(), r#"{}"#);
    }
}
