//! The hook that finds an item's lyrics, LRC or plain text, from a provider on the network.

use std::time::Duration;

use larafin_db::Item;

use super::brief::brief_json;
use super::{failed, within};
use crate::host::Caller;

/// On the path of a track's lyrics request: a lyrics provider answers over the network.
pub(crate) const LYRICS_BUDGET: Duration = Duration::from_secs(10);

/// `lyrics`: the first extension with lyrics for the item answers, LRC or plain text.
pub async fn find_lyrics(item: &Item) -> Option<String> {
    let providers = crate::extensions::with_hook("lyrics");
    if providers.is_empty() {
        return None;
    }
    let sent = brief_json(item).await.inspect_err(|error| tracing::error!(hook = "lyrics", "{error}")).ok()?;
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(LYRICS_BUDGET)).await?;
            hooks.call_find_lyrics(&sent).await
        };
        match within(LYRICS_BUDGET, answer).await {
            Ok(Ok(Some(lyrics))) => return Some(lyrics),
            Ok(Ok(None)) => {}
            Ok(Err(error)) => failed(&extension, "lyrics", error),
            Err(error) => failed(&extension, "lyrics", format!("{error:#}")),
        }
    }
    None
}
