//! Jellyfin's server strings (Localization/Core) in the server's culture, each falling back to en-US.

use std::collections::HashMap;
use std::sync::LazyLock;

pub(crate) static CORE: LazyLock<HashMap<String, HashMap<String, String>>> =
    LazyLock::new(|| serde_json::from_str(include_str!("../../../../resources/jellyfin/localization/core.json")).expect("valid strings"));

/// The string `key` in `culture` (or its language, then en-US), with `{0}`, `{1}`… replaced by `args`.
pub(crate) fn text(culture: &str, key: &str, args: &[&str]) -> String {
    let language = culture.split('-').next().unwrap_or(culture);
    let template = [culture, language, "en-US"]
        .iter()
        .find_map(|c| CORE.iter().find(|(name, _)| name.eq_ignore_ascii_case(c)).and_then(|(_, t)| t.get(key)))
        .map_or(key, String::as_str);
    let (mut out, mut rest) = (String::new(), template);
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let tail = &rest[start + 1..];
        match tail.find('}').and_then(|end| Some((tail[..end].parse::<usize>().ok().filter(|i| *i < args.len())?, end))) {
            Some((i, end)) => {
                out.push_str(args[i]);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('{');
                rest = tail;
            }
        }
    }
    out + rest
}

/// [`text`] in the server's culture.
pub async fn server(key: &str, args: &[&str]) -> laravel::Result<String> {
    Ok(text(&laravel::resolve::<larafin_preferences::Preferences>().await?.ui_culture().await?, key, args))
}

#[cfg(test)]
mod tests {
    use super::text;

    #[test]
    fn picks_the_culture_then_its_language_then_english() {
        assert_eq!(text("fr", "UserCreatedWithName", &["{1} bob"]), "L'utilisateur {1} bob a été créé");
        assert_eq!(text("fr-FR", "TasksLibraryCategory", &[]), "Médiathèque");
        assert_eq!(text("xx", "UserOnlineFromDevice", &["bob", "TV"]), "bob is online from TV");
        assert_eq!(text("en-US", "Missing", &[]), "Missing");
    }
}
