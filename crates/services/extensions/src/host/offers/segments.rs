//! The segments an extension finds in an item (intro, outro, recap and the rest), kept as the item's media segments.

use laravel::db;
use laravel::model::create;
use laravel::str::Uuid;

use larafin_db::MediaSegment;

use crate::bindings::larafin::extension::types::{Segment, SegmentKind};
use crate::host::state::State;

impl State {
    pub(crate) async fn save_segments(&mut self, item: String, segments: Vec<Segment>) {
        if self.allow("segments").is_err() {
            return;
        }
        let Ok(item) = Uuid::parse_str(&item) else { return };
        if let Err(error) = replace_segments(&self.id, item, &segments).await {
            tracing::error!(%error, extension = &*self.id, "segments not saved");
        }
    }
}

pub(crate) fn kind_name(kind: SegmentKind) -> &'static str {
    match kind {
        SegmentKind::Unknown => "Unknown",
        SegmentKind::Commercial => "Commercial",
        SegmentKind::Preview => "Preview",
        SegmentKind::Recap => "Recap",
        SegmentKind::Outro => "Outro",
        SegmentKind::Intro => "Intro",
    }
}

pub(crate) async fn replace_segments(extension: &str, item: Uuid, segments: &[Segment]) -> laravel::Result<()> {
    let ticks = |seconds: f64| (seconds * 10_000_000.0).round() as i64;
    let kept: Vec<(&'static str, i64, i64)> = segments.iter().filter(|s| s.end_seconds > s.start_seconds).map(|s| (kind_name(s.kind), ticks(s.start_seconds), ticks(s.end_seconds))).collect();
    let extension = extension.to_owned();
    db::transaction(async move |_| {
        MediaSegment::query().filter(MediaSegment::item_id.eq(item) & MediaSegment::extension.eq(extension.clone())).delete().await?;
        for (kind, start_ticks, end_ticks) in kept {
            create!(MediaSegment { item_id: item, extension: extension.clone(), kind: kind.to_owned(), start_ticks, end_ticks }).await?;
        }
        Ok(())
    })
    .await
}
