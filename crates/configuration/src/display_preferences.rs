use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum ScrollDirection {
    Horizontal,
    Vertical,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum SortOrder {
    Ascending,
    Descending,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct DisplayPreferencesDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_indexing: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_height: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary_image_width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_prefs: Option<std::collections::BTreeMap<String, Option<String>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scroll_direction: Option<ScrollDirection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_backdrop: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remember_sorting: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<SortOrder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub show_sidebar: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_preferences_dto_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&DisplayPreferencesDto::default()).unwrap(), r#"{}"#);
    }
}
