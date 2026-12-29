use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum TrickplayScanBehavior {
    Blocking,
    NonBlocking,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum ProcessPriorityClass {
    Normal,
    Idle,
    High,
    RealTime,
    BelowNormal,
    AboveNormal,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Clone, Default, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct TrickplayOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_hw_acceleration: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_hw_encoding: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enable_key_frame_only_extraction: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_behavior: Option<TrickplayScanBehavior>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_priority: Option<ProcessPriorityClass>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_resolutions: Option<Vec<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_width: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_height: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub qscale: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub jpeg_quality: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_threads: Option<i32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trickplay_options_default_is_empty_object() {
        assert_eq!(serde_json::to_string(&TrickplayOptions::default()).unwrap(), r#"{}"#);
    }

    #[test]
    fn trickplay_options_enums_serialize_as_variant_names() {
        assert_eq!(serde_json::to_string(&TrickplayOptions { scan_behavior: Some(TrickplayScanBehavior::NonBlocking), process_priority: Some(ProcessPriorityClass::BelowNormal), ..Default::default() }).unwrap(), r#"{"ScanBehavior":"NonBlocking","ProcessPriority":"BelowNormal"}"#);
    }
}
