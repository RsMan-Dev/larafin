//! The subtitles an extension provides: the matches for an item, and the file behind one of them.

use std::time::Duration;

use larafin_db::Item;

use super::brief::brief;
use super::{failed, within};
use crate::bindings::larafin::extension::types::{SubtitleFile, SubtitleInfo};
use crate::host::Caller;

/// Per extension: a subtitle provider answers from the network.
pub(crate) const SUBTITLE_BUDGET: Duration = Duration::from_secs(20);

/// `subtitles`: every extension's matches for the item in `language` (ISO 639-2), tagged with the extension's id.
pub async fn search_subtitles(item: &Item, language: &str) -> laravel::Result<Vec<(String, SubtitleInfo)>> {
    let providers = crate::extensions::with_hook("subtitles");
    if providers.is_empty() {
        return Ok(Vec::new());
    }
    let sent = serde_json::to_string(&brief(item).await?)?;
    let mut found = Vec::new();
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(SUBTITLE_BUDGET)).await?;
            hooks.call_search_subtitles(&sent, language).await
        };
        match within(SUBTITLE_BUDGET, answer).await {
            Ok(Ok(list)) => found.extend(list.into_iter().map(|s| (extension.manifest.id.clone(), s))),
            Ok(Err(error)) => failed(&extension, "subtitles", error),
            Err(error) => failed(&extension, "subtitles", format!("{error:#}")),
        }
    }
    Ok(found)
}

/// `subtitles`: the file behind an id `search_subtitles` gave; `None` when the extension is gone or failed.
pub async fn fetch_subtitle(extension: &str, id: &str) -> Option<SubtitleFile> {
    let extension = crate::extensions::get(extension).filter(|e| e.has("subtitles"))?;
    let server = extension.server.as_ref()?;
    let answer = async {
        let mut hooks = server.instance(Caller::default(), Some(SUBTITLE_BUDGET)).await?;
        hooks.call_fetch_subtitle(id).await
    };
    match within(SUBTITLE_BUDGET, answer).await {
        Ok(Ok(file)) => Some(file),
        Ok(Err(error)) => {
            failed(&extension, "subtitles", error);
            None
        }
        Err(error) => {
            failed(&extension, "subtitles", format!("{error:#}"));
            None
        }
    }
}
