use laravel::prelude::OrAbort;
use laravel::storage;
use larafin_db::Item;

use super::planner::{Cut, Plan};
use super::probe::{CACHED_SEGMENT_LIMIT, index, keyframes, span};
#[cfg(test)]
use crate::{args, subtitles};

/// Segments of `runtime` seconds cut every `length` seconds, for an encoded video. `lead`, where the film's first picture is:
/// ffmpeg counts a run's cuts from its first picture, placed on the grid of `fps`, so they are counted from there here too.
/// Counted from 0, a film whose picture starts late was cut elsewhere by each run, and the audio overlapped or had a hole at
/// every change of rate.
fn equal_cuts(runtime: f64, length: f64, lead: f64, fps: Option<f64>) -> Vec<Cut> {
    let (shift, half) = match fps.filter(|fps| *fps > 0.0 && lead > 0.001) {
        Some(fps) => ((lead * fps).round() / fps, 0.5 / fps),
        None => (0.0, 0.0),
    };
    // A tail under half a second joins the segment before: encoded apart, it would hold no video frame and stall the end.
    let count = ((runtime - shift - 0.5) / length).ceil().max(1.0) as usize;
    let at = |n: usize| if n == 0 { 0.0 } else { shift + n as f64 * length };
    (0..count)
        .map(|n| Cut {
            lead: 0.0,
            start: at(n),
            end: if n + 1 == count { runtime } else { at(n + 1) }.max(at(n) + 0.1),
            // The frame shown at `start` sits at `lead` in the file, not at its rounded place: the seek stops half a frame before it.
            seek: if n == 0 || half == 0.0 { at(n) } else { lead + n as f64 * length - half },
            packets: 0,
        })
        .collect()
}

/// Jellyfin's `DynamicHlsPlaylistGenerator.ComputeSegments`: a cut at the first key frame past each `length` seconds.
/// `probe` holds ffprobe's `packet,pts,flags` lines in decoding order, then `format,start,duration`.
fn keyframe_cuts(probe: &str, length: f64) -> Vec<Cut> {
    let (mut keys, mut packets, mut start, mut duration): (Vec<(f64, usize)>, usize, f64, f64) =
        (Vec::new(), 0, 0.0, 0.0);
    for line in probe.lines() {
        match line.split(',').collect::<Vec<_>>()[..] {
            ["packet", pts, flags, ..] => {
                if let (true, Ok(pts)) = (flags.contains('K'), pts.parse::<f64>()) {
                    keys.push((pts, packets));
                }
                packets += 1;
            }
            ["format", s, d, ..] => (start, duration) = (s.parse().unwrap_or(0.0), d.parse().unwrap_or(0.0)),
            _ => {}
        }
    }
    let keys: Vec<(f64, usize)> = keys.into_iter().map(|(pts, packet)| (pts - start, packet)).collect();
    split(&keys, packets, duration, length)
}

/// Segments of a video lasting `duration` seconds cut at its first key frame past each `length` seconds: `keys` holds
/// the times of its key frames and their rank among its `packets` packets, all 0 when unknown.
fn split(keys: &[(f64, usize)], packets: usize, duration: f64, length: f64) -> Vec<Cut> {
    let mut bounds = vec![(0.0, 0)];
    let mut wanted = length;
    for &(pts, packet) in keys {
        if pts >= wanted {
            bounds.push((pts, packet));
            wanted += length;
        }
    }
    bounds.push((duration.max(bounds[bounds.len() - 1].0), packets));
    bounds
        .windows(2)
        .enumerate()
        .map(|(n, pair)| {
            let ((from, first), (end, last)) = (pair[0], pair[1]);
            let next = keys.iter().map(|k| k.0).find(|&t| t > from).unwrap_or(end);
            // ffmpeg lands on the key frame at or before the time asked: between it and the next, as Jellyfin's +0.5 s.
            let seek = if n == 0 {
                0.0
            } else {
                from + (0.75 * (next - from)).min(0.5)
            };
            Cut {
                lead: if n == 0 { keys.first().map_or(0.0, |k| k.0) } else { 0.0 },
                start: from,
                end,
                seek,
                packets: last - first,
            }
        })
        .collect()
}

/// The runtime in seconds, exact when the probe kept its ticks.
pub(crate) fn runtime_of(ticks: Option<i64>, seconds: Option<i32>) -> Option<f64> {
    ticks.map(|t| t as f64 / 1e7).or(seconds.map(f64::from))
}

/// The segments of `item`, for a copied video on its key frames: from a Matroska file's index, else read once by ffprobe
/// and kept with the file's size and date.
pub(crate) async fn cuts(ffprobe: &str, item: &Item, plan: &Plan) -> laravel::Result<Vec<Cut>> {
    if !plan.keyed {
        // The exact runtime in ticks: 30.021 s ends on a 3.021 s segment, 30.6 s on a 0.6 s one.
        let runtime = runtime_of(item.media_data().and_then(|m| m.duration_ticks), item.runtime_seconds).or_abort(404)?;
        // The playlist is given without the file too: the segments then say what is missing.
        let read = async { span(ffprobe, &item.local_path()?).await };
        let lead = match read.await {
            Ok((start, _, first)) => first - start,
            Err(error) => {
                tracing::warn!(?error, "first picture not read: the cuts count from 0");
                0.0
            }
        };
        return Ok(equal_cuts(runtime, plan.segment_ms as f64 / 1000.0, lead, plan.fps));
    }
    let file = item.local_path()?;
    if let Some(keys) = index(&file).await? {
        let (start, duration, first) = span(ffprobe, &file).await?;
        let keys: Vec<(f64, usize)> = keys.into_iter().map(|t| (t - start, 0)).collect();
        let mut cuts = split(&keys, 0, duration, plan.segment_ms as f64 / 1000.0);
        // The index rounds the first key frame to 0; the packet itself decides where ffmpeg starts counting.
        cuts[0].lead = first - start;
        return Ok(cuts);
    }
    let key = keyframes(ffprobe, item).await?;
    Ok(keyframe_cuts(
        &String::from_utf8_lossy(
            &storage::disk("local")?
                .get_with_limit(&key, CACHED_SEGMENT_LIMIT)
                .await?,
        ),
        plan.segment_ms as f64 / 1000.0,
    ))
}

#[cfg(test)]
mod tests {
    use crate::hls::fixtures::truehd_plan;

    #[test]
    fn equal_cuts_cover_the_runtime() {
        let cuts = super::equal_cuts(7.5, 3.0, 0.0, None);
        assert_eq!((cuts.len(), cuts[2].start, cuts[2].end), (3, 6.0, 7.5));
    }

    #[test]
    fn a_tail_under_half_a_second_joins_the_last_segment() {
        let runtime = super::runtime_of(Some(300_210_000), Some(30)).unwrap();
        let cuts = super::equal_cuts(runtime, 3.0, 0.0, None);
        assert_eq!(
            (runtime, cuts.len(), cuts[9].end, super::runtime_of(None, Some(30))),
            (30.021, 10, 30.021, Some(30.0))
        );
        let cuts = super::equal_cuts(30.6, 3.0, 0.0, None);
        assert_eq!(
            (cuts.len(), cuts[9].end, cuts[10].start, cuts[10].end),
            (11, 30.0, 30.0, 30.6)
        );
        assert_eq!(super::subtitles::muxer_of("subrip"), Some("srt"));
    }

    #[test]
    fn keyframe_cuts_fall_on_the_first_key_frame_past_each_six_seconds() {
        let probe = "packet,0.0,K__\npacket,3.0,___\npacket,7.0,K__\npacket,9.0,___\npacket,13.0,K_\npacket,14.0,K__\nformat,0.0,16.0\n";
        let cuts = super::keyframe_cuts(probe, 6.0);
        let spans: Vec<_> = cuts.iter().map(|c| (c.start, c.end, c.packets)).collect();
        assert_eq!(spans, [(0.0, 7.0, 2), (7.0, 13.0, 2), (13.0, 16.0, 2)]);
        assert_eq!((cuts[0].seek, cuts[1].seek), (0.0, 7.5));
    }

    /// ffmpeg counts from the seek point: a stream started an hour in lost its first hour of sound to a second cut.
    #[test]
    fn a_stream_started_further_in_keeps_its_sound() {
        let args = super::args::progressive("ffmpeg", std::path::Path::new("film.mkv"), &truehd_plan("aac", None), 3600.0, "ts").unwrap();
        let args: Vec<&str> = args.iter().filter_map(|a| a.to_str()).collect();
        assert!(args.contains(&"3600.000000") && args.contains(&"atrim=start=0.000000"), "{args:?}");
    }
}
