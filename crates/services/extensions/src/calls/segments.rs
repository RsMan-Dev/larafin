//! The segments an extension finds in an item: asks each detector for the item's segments and keeps what it answered.

use std::time::Duration;

use larafin_db::Item;

use super::brief::brief;
use super::{failed, within};
use crate::host::{Caller, replace_segments};

/// Per item: a detector reads several episodes' frames through ffmpeg.
pub(crate) const SEGMENT_BUDGET: Duration = Duration::from_secs(30 * 60);

/// `segments`: asks each extension for the item's segments and keeps what it answered.
pub async fn detect_segments(item: &Item) -> laravel::Result<usize> {
    let detectors = crate::extensions::with_hook("segments");
    if detectors.is_empty() {
        return Ok(0);
    }
    let sent = serde_json::to_string(&brief(item).await?)?;
    let mut found = 0;
    for extension in detectors {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(SEGMENT_BUDGET)).await?;
            hooks.call_detect_segments(&sent).await
        };
        match within(SEGMENT_BUDGET, answer).await {
            Ok(Ok(segments)) => {
                found += segments.len();
                replace_segments(&extension.manifest.id, item.id, &segments).await?;
            }
            Ok(Err(error)) => failed(&extension, "segments", error),
            Err(error) => failed(&extension, "segments", format!("{error:#}")),
        }
    }
    Ok(found)
}
