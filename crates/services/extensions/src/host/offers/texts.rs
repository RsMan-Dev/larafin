//! The texts an extension ships in its `lang.<language>.yml` files, which the request's language picks.

use crate::host::state::State;

impl State {
    pub(crate) async fn translate(&mut self, key: String, params: Vec<(String, String)>, locale: Option<String>) -> String {
        let requested = locale.or_else(|| self.caller.locale.clone()).map(|tag| language(&tag));
        let mut text = requested.and_then(|lang| self.texts.get(&lang)?.get(&key).cloned());
        if text.is_none() {
            let culture = match laravel::resolve::<larafin_preferences::Preferences>().await {
                Ok(preferences) => preferences.ui_culture().await.unwrap_or_default(),
                Err(_) => String::new(),
            };
            let default = language(&culture);
            text = self.texts.get(&default).and_then(|texts| texts.get(&key)).cloned();
        }
        let mut text = text.unwrap_or(key);
        for (name, value) in params {
            text = text.replace(&format!("{{{name}}}"), &value);
        }
        text
    }
}

/// The primary subtag of a language tag, lowercase: `fr` for `fr-FR`.
pub(crate) fn language(tag: &str) -> String {
    tag.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase()
}
