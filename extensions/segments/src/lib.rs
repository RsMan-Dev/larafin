//! Intros, recaps, credits and previews of each video: from the chapter names and the online databases when an item
//! is scanned, and from the frames a season's episodes share by the `detect` task. Each source keeps what it found in
//! the store, and the item gets the first source's segment of each kind, chapters and databases before frames.

mod audio;
mod chapters;
mod video;

use larafin_sdk::{Extension, Segment, SegmentKind, host, serde_json};

const KINDS: [(SegmentKind, &str); 6] = [
    (SegmentKind::Intro, "Intro"),
    (SegmentKind::Outro, "Outro"),
    (SegmentKind::Recap, "Recap"),
    (SegmentKind::Preview, "Preview"),
    (SegmentKind::Commercial, "Commercial"),
    (SegmentKind::Unknown, "Unknown"),
];

/// Adds the segments of kinds not found yet.
fn merge(into: &mut Vec<Segment>, found: Vec<Segment>) {
    let known: Vec<SegmentKind> = into.iter().map(|s| s.kind).collect();
    into.extend(found.into_iter().filter(|s| !known.contains(&s.kind)));
}

/// One `Kind start end` line per segment.
fn encode(segments: &[Segment]) -> Vec<u8> {
    let name = |kind| KINDS.iter().find(|(k, _)| *k == kind).map_or("Unknown", |(_, n)| *n);
    segments
        .iter()
        .map(|s| format!("{} {} {}\n", name(s.kind), s.start_seconds, s.end_seconds))
        .collect::<String>()
        .into_bytes()
}

fn decode(bytes: &[u8]) -> Vec<Segment> {
    let line = |l: &str| {
        let mut parts = l.split(' ');
        let name = parts.next()?;
        let kind = KINDS.iter().find(|(_, n)| *n == name)?.0;
        Some(Segment {
            kind,
            start_seconds: parts.next()?.parse().ok()?,
            end_seconds: parts.next()?.parse().ok()?,
        })
    };
    String::from_utf8_lossy(bytes).lines().filter_map(line).collect()
}

fn stored(source: &str, item: &str) -> Vec<Segment> {
    host::get(&format!("{source}:{item}"))
        .map(|b| decode(&b))
        .unwrap_or_default()
}

/// The chapters' and databases' segments first, the frames' for the kinds they missed.
fn combined(item: &str, listed: Vec<Segment>) -> Vec<Segment> {
    let mut segments = listed;
    merge(&mut segments, stored("frames", item));
    segments
}

/// Called by the `detect` task with what the frames show, for an item already scanned.
fn fingerprinted(item: &str, found: Vec<Segment>) {
    host::set(&format!("frames:{item}"), &encode(&found));
    host::save_segments(item, &combined(item, stored("listed", item)));
}

struct Segments;

impl Extension for Segments {
    fn detect_segments(item: String) -> Result<Vec<Segment>, String> {
        let item: chapters::Item = serde_json::from_str(&item).map_err(|e| e.to_string())?;
        let listed = chapters::detect(&item)?;
        host::set(&format!("listed:{}", item.id), &encode(&listed));
        Ok(combined(&item.id, listed))
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "detect" => video::run(),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(Segments);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_segments_read_back_and_listed_ones_win() {
        let s = |kind, start_seconds, end_seconds| Segment {
            kind,
            start_seconds,
            end_seconds,
        };
        let frames = vec![s(SegmentKind::Intro, 3.5, 93.0), s(SegmentKind::Outro, 1300.0, 1400.0)];
        let back = decode(&encode(&frames));
        assert_eq!(
            back.iter()
                .map(|x| (x.kind, x.start_seconds, x.end_seconds))
                .collect::<Vec<_>>(),
            vec![(SegmentKind::Intro, 3.5, 93.0), (SegmentKind::Outro, 1300.0, 1400.0)]
        );
        let mut listed = vec![s(SegmentKind::Intro, 0.0, 90.0)];
        merge(&mut listed, back);
        assert_eq!(
            listed.iter().map(|x| (x.kind, x.start_seconds)).collect::<Vec<_>>(),
            vec![(SegmentKind::Intro, 0.0), (SegmentKind::Outro, 1300.0)]
        );
    }
}
