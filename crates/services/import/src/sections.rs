//! Jellyfin's settings: its XML files as the dashboard sections, typed after the defaults of each key.

use std::path::Path;

use serde_json::{Map, Number, Value};
use larafin_xml::{Node, tree};

/// Each `*.xml` of Jellyfin's settings folder as the dashboard section of the same name.
pub(crate) async fn sections(dir: &Path) -> laravel::Result<Vec<(String, Value)>> {
    let config = laravel::config();
    let server = config.section::<larafin_settings::Server>();
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return Ok(out) };
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        let Some(key) = path.file_stem().and_then(|s| s.to_str()).filter(|_| path.extension().is_some_and(|e| e == "xml")) else { continue };
        let Some(root) = tree(&tokio::fs::read_to_string(&path).await?) else { continue };
        let key = key.to_ascii_lowercase();
        out.push((key.clone(), xml_value(&root, Some(&larafin_preferences::defaults(&key, &server.name)))));
    }
    Ok(out)
}

/// An XmlSerializer element as JSON, typed after `default` (Jellyfin's defaults for that key) when there is one.
pub(crate) fn xml_value(node: &Node, default: Option<&Value>) -> Value {
    if node.attr("xsi:nil") == Some("true") {
        return Value::Null;
    }
    match default {
        Some(Value::Bool(_)) => Value::Bool(node.text.trim() == "true"),
        Some(Value::Number(_)) => number(&node.text),
        Some(Value::Array(d)) => Value::Array(node.kids.iter().map(|k| xml_value(k, d.first())).collect()),
        Some(Value::Object(d)) => object(node, Some(d)),
        // `<X />` is an empty list or an empty text alike; null reads as either.
        _ if node.kids.is_empty() && node.text.is_empty() => Value::Null,
        _ if node.kids.is_empty() => leaf(node),
        _ if list_like(node) => Value::Array(node.kids.iter().map(|k| xml_value(k, None)).collect()),
        _ => object(node, None),
    }
}

fn object(node: &Node, default: Option<&Map<String, Value>>) -> Value {
    Value::Object(node.kids.iter().map(|k| (k.name.clone(), xml_value(k, default.and_then(|d| d.get(&k.name))))).collect())
}

fn number(text: &str) -> Value {
    serde_json::from_str::<Number>(text.trim()).map_or_else(|_| Value::String(text.to_owned()), Value::Number)
}

/// Without a default: `<int>` items and plain integers are numbers, `true`/`false` booleans, the rest text.
fn leaf(node: &Node) -> Value {
    let integer = |t: &str| t.strip_prefix('-').unwrap_or(t).bytes().all(|c| c.is_ascii_digit()) && !t.is_empty() && (t.len() == 1 || !t.starts_with('0'));
    match (node.name.as_str(), node.text.trim()) {
        ("int" | "long" | "double", t) => number(t),
        (_, t) if integer(t) => number(t),
        (_, "true") => Value::Bool(true),
        (_, "false") => Value::Bool(false),
        _ => Value::String(node.text.clone()),
    }
}

/// `<string>`-style item lists, or several children of one name.
fn list_like(node: &Node) -> bool {
    let first = &node.kids[0].name;
    // XmlSerializer names a list's items after their type: `<TypeOptions><TypeOptions>` is a list even with one item.
    node.kids.iter().all(|k| &k.name == first) && (node.kids.len() > 1 || first.starts_with(|c: char| c.is_ascii_lowercase()) || *first == node.name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_takes_the_types_of_the_defaults() {
        let xml = r#"<ServerConfiguration xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><ServerName>rt</ServerName><QuickConnectAvailable>true</QuickConnectAvailable><LibraryMonitorDelay>60</LibraryMonitorDelay><CodecsUsed /><SortRemoveWords><string>the</string><string>a</string></SortRemoveWords><CachePath xsi:nil="true" /><Extra>12</Extra></ServerConfiguration>"#;
        let default: Value = serde_json::from_str(r#"{"ServerName":"","QuickConnectAvailable":false,"LibraryMonitorDelay":0,"CodecsUsed":[""],"SortRemoveWords":[""]}"#).unwrap();
        let value = xml_value(&tree(xml).unwrap(), Some(&default));
        let want: Value = serde_json::from_str(r#"{"ServerName":"rt","QuickConnectAvailable":true,"LibraryMonitorDelay":60,"CodecsUsed":[],"SortRemoveWords":["the","a"],"CachePath":null,"Extra":12}"#).unwrap();
        assert_eq!(value, want);
    }

    #[test]
    fn a_single_item_named_after_its_list_is_a_list() {
        let xml = "<LibraryOptions><TypeOptions><TypeOptions><Type>Movie</Type><MetadataFetchers><string>TheMovieDb</string></MetadataFetchers></TypeOptions></TypeOptions></LibraryOptions>";
        let defaults = serde_json::to_value(larafin_configuration::LibraryOptions::default()).unwrap();
        let value = xml_value(&tree(xml).unwrap(), Some(&defaults));
        assert_eq!(value["TypeOptions"][0]["Type"], "Movie");
        serde_json::from_value::<larafin_configuration::LibraryOptions>(value).unwrap();
    }
}
