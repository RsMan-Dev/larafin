use serde::Serialize;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct RemoteImage {
    pub(crate) provider_name: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) thumbnail_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) height: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) community_rating: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) vote_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) language: Option<String>,
    #[serde(rename = "Type")]
    pub(crate) kind: &'static str,
    pub(crate) rating_type: &'static str,
}

impl RemoteImage {
    /// A picture with no size, language or vote: the providers' own fields are set on top of it.
    pub(crate) fn new(provider_name: &'static str, url: Option<String>, kind: &'static str) -> Self {
        Self { provider_name, url, thumbnail_url: None, height: None, width: None, community_rating: None, vote_count: None, language: None, kind, rating_type: "Score" }
    }
}
