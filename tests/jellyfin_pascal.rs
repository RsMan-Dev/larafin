use app::jellyfin::pascal::{Pascal, Verbatim, pascal};
use serde::Serialize;
use serde_json::json;

#[derive(Serialize)]
struct Inner {
    run_time_ticks: i64,
    tags: Vec<String>,
}

#[derive(Serialize)]
struct Outer {
    user_data: Inner,
    #[serde(flatten)]
    extra: Inner2,
    image_blur_hashes: Verbatim<serde_json::Value>,
    nested: serde_json::Value,
    kind: Kind,
    maybe: Option<Inner>,
}

#[derive(Serialize)]
struct Inner2 {
    series_name: &'static str,
}

#[derive(Serialize)]
enum Kind {
    Movie,
}

#[test]
fn renames_fields_and_map_keys_but_not_verbatim_data() {
    assert_eq!(pascal("user_data"), "UserData");
    assert_eq!(pascal("id"), "Id");
    assert_eq!(pascal("Index"), "Index");
    let value = Outer {
        user_data: Inner { run_time_ticks: 5, tags: vec!["a_b".into()] },
        extra: Inner2 { series_name: "S" },
        image_blur_hashes: Verbatim(json!({ "Primary": { "aa1e9c": "hash" } })),
        nested: json!({ "media_streams": [{ "is_default": true }] }),
        kind: Kind::Movie,
        maybe: None,
    };
    assert_eq!(
        serde_json::to_value(Pascal(&value)).unwrap(),
        json!({
            "UserData": { "RunTimeTicks": 5, "Tags": ["a_b"] },
            "SeriesName": "S",
            "ImageBlurHashes": { "Primary": { "aa1e9c": "hash" } },
            "Nested": { "MediaStreams": [{ "IsDefault": true }] },
            "Kind": "Movie",
            "Maybe": null,
        })
    );
    assert_eq!(serde_json::to_value(Verbatim(json!({ "a_b": 1 }))).unwrap(), json!({ "a_b": 1 }));
}

#[test]
fn numbers_inside_values_stay_numbers() {
    let value = serde_json::json!({ "index_number": 2, "rating": 7.5 });
    assert_eq!(serde_json::to_string(&Pascal(value)).unwrap(), r#"{"IndexNumber":2,"Rating":7.5}"#);
}
