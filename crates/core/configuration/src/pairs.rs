use serde::Serialize;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NameValuePair {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct NameGuidPair {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_value_pair_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&NameValuePair::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn name_guid_pair_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&NameGuidPair::default()).unwrap(), r#"{}"#);
    }
}
