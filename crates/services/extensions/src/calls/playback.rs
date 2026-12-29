//! The hooks on the path of a play: the decision that refuses or redirects it, and the intros played before an item.

use std::time::Duration;

use laravel::str::Uuid;

use super::{failed, within};
use crate::bindings::larafin::extension::types::PlaybackDecision;
use crate::host::Caller;

/// On the path of every `PlaybackInfo`.
pub(crate) const PLAYBACK_BUDGET: Duration = Duration::from_secs(3);

/// `playback`: the first extension that refuses or redirects decides; one that fails or runs late lets the stream start.
pub async fn playback_start(item: Uuid, user: Uuid, device: Option<String>) -> PlaybackDecision {
    let (item, user) = (item.simple().to_string(), user.simple().to_string());
    for extension in crate::extensions::with_hook("playback") {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(PLAYBACK_BUDGET)).await?;
            hooks.call_playback_start(&item, &user, device.as_deref()).await
        };
        match within(PLAYBACK_BUDGET, answer).await {
            Ok(PlaybackDecision::Allow) => {}
            Ok(decision) => return decision,
            Err(error) => failed(&extension, "playback", format!("{error:#}")),
        }
    }
    PlaybackDecision::Allow
}

/// On the path of a play: the videos come from the library or a short list.
pub(crate) const INTROS_BUDGET: Duration = Duration::from_secs(5);

/// `intros`: the videos every extension plays before `item`, in order; one that fails or runs late adds none.
pub async fn intros(item: Uuid, user: Uuid) -> Vec<Uuid> {
    let (item, user) = (item.simple().to_string(), user.simple().to_string());
    let mut found = Vec::new();
    for extension in crate::extensions::with_hook("intros") {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(INTROS_BUDGET)).await?;
            hooks.call_intros(&item, &user).await
        };
        match within(INTROS_BUDGET, answer).await {
            Ok(Ok(ids)) => found.extend(ids.iter().filter_map(|id| Uuid::parse_str(id).ok())),
            Ok(Err(error)) => failed(&extension, "intros", error),
            Err(error) => failed(&extension, "intros", format!("{error:#}")),
        }
    }
    found
}
