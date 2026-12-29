use serde::Serialize;

/// The stored `branding` section, as Jellyfin's `GetNamedConfiguration` returns it: the DTO and the splash screen file.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct BrandingOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_disclaimer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splashscreen_enabled: Option<bool>,
    pub splashscreen_location: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct BrandingOptionsDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_disclaimer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub custom_css: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub splashscreen_enabled: Option<bool>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn branding_options_default_serializes_only_the_unskipped_field() {
        assert_eq!(serde_json::to_string(&BrandingOptions::default()).unwrap(), r#"{"SplashscreenLocation":null}"#);
    }

    #[test]
    fn branding_options_dto_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&BrandingOptionsDto::default()).unwrap(), r#"{}"#);
    }
}
