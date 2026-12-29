//! What the web client of an extension loads: its module, style, texts and public settings, and the language its texts are sent in.

use std::collections::BTreeMap;

use serde::Serialize;

use super::registry::{Extension, all};
use super::store::public_settings;

/// What the web client loads, shared with every page.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Client {
    id: String,
    module: Option<String>,
    style: Option<String>,
    /// `lang.<language>.yml` URLs, one per language it ships.
    texts: Vec<String>,
    /// Its texts in the request's language only, parsed; the URL of `texts` is the fallback.
    strings: BTreeMap<String, serde_json::Value>,
    slots: Vec<String>,
    /// Its public settings, the `secret` ones left out: read without a request of its own.
    settings: BTreeMap<String, serde_json::Value>,
}

/// The web clients, with their texts in `lang` (when they ship it) and their public settings.
pub async fn clients(lang: Option<&str>) -> laravel::Result<Vec<Client>> {
    let mut clients = Vec::new();
    for e in all().iter().filter(|e| e.enabled && (e.client || e.style)) {
        let settings = public_settings(e).await?;
        let strings = lang.and_then(|l| e.strings.get(l).map(|v| (l.to_owned(), v.clone()))).into_iter().collect();
        clients.push(Client { id: e.manifest.id.clone(), module: e.client.then(|| shown(e, "client.js")), style: e.style.then(|| shown(e, "style.css")), texts: texts(e), strings, slots: e.manifest.slots.clone(), settings });
    }
    Ok(clients)
}

/// The language an extension's texts are sent in: the `larafin-language` cookie the user chose, else the first `Accept-Language` tag.
pub fn wanted_language(cookie: Option<&str>, accept: Option<&str>) -> Option<String> {
    let tag = cookie.filter(|c| !c.is_empty()).or(accept)?;
    let lang = tag.split(['-', '_']).next()?.trim().to_ascii_lowercase();
    (!lang.is_empty() && lang != "*").then_some(lang)
}

/// The URL of one file of an extension, its stamp in the path: the cache never serves a stale file.
fn shown(e: &Extension, file: &str) -> String {
    format!("/extensions/{}/{}/{file}", e.manifest.id, e.stamp)
}

/// The `lang.<language>.yml` URLs of an extension, one per language it ships, whether it is enabled or not.
pub fn texts(e: &Extension) -> Vec<String> {
    e.langs.iter().map(|l| shown(e, &format!("lang.{l}.yml"))).collect()
}

/// `fr` for `lang.fr.yml`; a file name that is not a translation gives `None`.
pub fn lang_of(file: &str) -> Option<&str> {
    file.strip_prefix("lang.")?.strip_suffix(".yml").filter(|l| (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase()))
}

/// A web module of an extension, `client.js` or one it imports: a plain `name.js`, nothing that leaves its folder.
pub fn is_module(file: &str) -> bool {
    file.strip_suffix(".js").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

#[cfg(test)]
#[cfg(test)]
mod lang_tests {
    #[test]
    fn the_texts_sent_follow_the_cookie_then_the_browser() {
        assert_eq!(super::wanted_language(Some("en-US"), Some("fr-FR")), Some("en".into()));
        assert_eq!(super::wanted_language(Some(""), Some("fr-FR")), Some("fr".into()));
        assert_eq!(super::wanted_language(None, Some("*")), None);
        assert_eq!(super::wanted_language(None, None), None);
    }

    #[test]
    fn lang_of_reads_only_translation_files() {
        assert_eq!(super::lang_of("lang.fr.yml"), Some("fr"));
        assert_eq!(super::lang_of("lang.../x.yml"), None);
        assert_eq!(super::lang_of("client.js"), None);
        assert!(super::is_module("client.js") && super::is_module("quality-tags.js"));
        assert!(!super::is_module("../x.js") && !super::is_module(".js") && !super::is_module("a.js.map"));
    }
}

#[cfg(test)]
#[cfg(test)]
mod slot_tests {
    #[test]
    fn manifest_slots_reach_the_client() {
        let manifest: super::super::manifest::Manifest = serde_json::from_str(r#"{"id":"x","slots":["player.controls","page:x"]}"#).unwrap();
        let client = super::Client { id: manifest.id.clone(), module: None, style: None, texts: vec![], strings: Default::default(), slots: manifest.slots.clone(), settings: Default::default() };
        assert_eq!(serde_json::to_value(&client).unwrap()["slots"], serde_json::json!(["player.controls", "page:x"]));
    }
}
