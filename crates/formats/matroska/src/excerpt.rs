//! Subtitle blocks of a Matroska file read through its Cues, written as a small Matroska file of their own.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use crate::blocks::{block_fields, cluster_body, cluster_stamp, element_at, probe};
use crate::counts::frames;
use crate::ebml::{
    ATTACHMENTS, BLOCK_GROUP, CLUSTER, CUE_CLUSTER_POSITION, CUE_POINT, CUE_RELATIVE_POSITION, CUE_TIME, CUE_TRACK, CUE_TRACK_POSITIONS,
    ELEMENT_LIMIT, INFO, SEGMENT, SIMPLE_BLOCK, TIMESTAMP, TRACK_ENTRY, TRACKS, child, children, put,
};
use crate::index::{Index, SUBTITLE, Track};
use crate::reads::{advise_random, head, parallel, pread};

/// The most subtitle bytes held in memory: a PGS film is tens of megabytes.
const EXCERPT_LIMIT: usize = 256 << 20;

/// An excerpt written by `excerpt`: the ffmpeg stream indexes it checks and holds, its subtitle block count, and whether
/// the count came from the writer rather than the Tags.
pub struct Excerpt {
    pub streams: Vec<u32>,
    pub blocks: usize,
    pub by_writer: bool,
}

/// The subtitle tracks `wanted` (ffmpeg stream indexes) of `file`, read block by block from the cues and checked against
/// the block count mkvmerge declares for each (or the writer rule). The blocks go into `out`, a small Matroska file with
/// the same header, Info and every TrackEntry, so every stream keeps its index and ffmpeg converts it as the whole file.
/// Each subtitle block sits in a cluster stamped with its cue's time and keeps a zero timecode; the first block of every
/// track is kept at its original place, so ffmpeg finds the same start time. `required`, when given, must pass: None
/// otherwise. None when the index can not be trusted.
pub fn excerpt(file: &Path, wanted: &[u32], out: &Path, required: Option<u32>, fonts_too: bool) -> Option<Excerpt> {
    let index = Index::open(file)?;
    let counts = frames(&index)?;
    let cues = index.cues.as_ref()?;
    let f = &index.file;
    advise_random(f);
    // The subtitle tracks asked for. The required one must pass; the others that fail the check are left out.
    let mut kept: Vec<(u32, &Track, Option<&Vec<u64>>)> = Vec::new();
    for &s in wanted {
        let picked = index.tracks.get(s as usize).and_then(|t| {
            let frames = t.uid.and_then(|uid| counts.get(&uid));
            (t.kind == SUBTITLE).then_some((t, frames))
        });
        match picked {
            Some((t, frames)) => kept.push((s, t, frames)),
            None if Some(s) == required => return None,
            None => {}
        }
    }
    kept.sort_by_key(|k| k.0);
    let numbers: BTreeSet<u64> = kept.iter().map(|k| k.1.number).collect();
    // Every cue of a kept track: its track, cluster, relative position and time in ticks.
    let mut cued = BTreeSet::new();
    let mut points: Vec<(u64, u64, Option<u64>, u64)> = Vec::new();
    for point in children(cues).filter(|c| c.0 == CUE_POINT).map(|c| c.1) {
        let time = child(point, CUE_TIME)?;
        for pos in children(point).filter(|c| c.0 == CUE_TRACK_POSITIONS).map(|c| c.1) {
            let Some(track) = child(pos, CUE_TRACK).filter(|t| numbers.contains(t)) else {
                continue;
            };
            cued.insert(track);
            let cluster = index.segment.checked_add(child(pos, CUE_CLUSTER_POSITION)?)?;
            points.push((track, cluster, child(pos, CUE_RELATIVE_POSITION), time));
        }
    }
    // Where each block is: its offset, with its track and its time in ticks.
    let mut targets: BTreeMap<u64, (u64, i64)> = BTreeMap::new();
    // A cue with a relative position: the cluster's body is read once per cluster, in parallel, then each block once.
    let clusters: Vec<u64> = points
        .iter()
        .filter(|p| p.2.is_some())
        .map(|p| p.1)
        .collect::<BTreeSet<u64>>()
        .into_iter()
        .collect();
    // A cluster's size is written in eight bytes by mkvmerge and ffmpeg alike, so its body starts 12 bytes in: the first
    // and last clusters are checked, and the header of each cluster is read only if they disagree.
    let eight_bytes = [clusters.first(), clusters.last()]
        .into_iter()
        .flatten()
        .all(|&c| pread(f, c + 4, 1).is_some_and(|b| b.first() == Some(&0x01)));
    let mut bodies = BTreeMap::new();
    if eight_bytes {
        for &cluster in &clusters {
            bodies.insert(cluster, cluster + 12);
        }
    } else {
        for (cluster, body) in clusters.iter().zip(parallel(&clusters, |c| cluster_body(f, c))) {
            bodies.insert(*cluster, body??.0);
        }
    }
    for &(track, cluster, rel, time) in &points {
        let Some(rel) = rel else { continue };
        let at = bodies.get(&cluster)?.checked_add(rel)?;
        let time = i64::try_from(time).ok()?;
        if let Some(old) = targets.insert(at, (track, time))
            && old != (track, time)
        {
            return None;
        }
    }
    // A cue without one: its cluster's children are walked, and every block of a kept track is taken.
    let mut walked = BTreeSet::new();
    for &(_, cluster, rel, _) in &points {
        if rel.is_some() || !walked.insert(cluster) {
            continue;
        }
        let (body, end) = cluster_body(f, cluster)?;
        let stamp = i64::try_from(cluster_stamp(f, body, end)?).ok()?;
        let mut at = body;
        while at < end {
            let (id, next, found, tc) = probe(f, at)?;
            if (id == SIMPLE_BLOCK || id == BLOCK_GROUP)
                && numbers.contains(&found)
                && let Some(old) = targets.insert(at, (found, stamp + tc))
                && old != (found, stamp + tc)
            {
                return None;
            }
            at = next;
        }
    }
    // The completeness check: each track holds as many blocks as declared, or the writer rule holds for it.
    let mut per_track: HashMap<u64, u64> = HashMap::new();
    for &(track, _) in targets.values() {
        *per_track.entry(track).or_default() += 1;
    }
    let trusted_writer = ["libebml", "lavf", "mkvmerge"].iter().any(|w| index.writer.contains(w));
    let mut by_writer = false;
    let mut passed = Vec::new();
    for &(stream, t, frames) in &kept {
        let counted = per_track.get(&t.number).copied().unwrap_or(0);
        let ok = match frames {
            Some(frames) => frames.contains(&counted),
            None => {
                let ok = trusted_writer && cued.contains(&t.number);
                by_writer |= ok;
                ok
            }
        };
        if ok {
            passed.push((stream, t));
        } else if Some(stream) == required {
            return None;
        }
    }
    let passed_numbers: BTreeSet<u64> = passed.iter().map(|p| p.1.number).collect();
    // The subtitle blocks of the passed tracks, read in parallel and checked against what was found.
    let chosen: Vec<u64> = targets
        .iter()
        .filter(|(_, (track, _))| passed_numbers.contains(track))
        .map(|(at, _)| *at)
        .collect();
    let mut groups: BTreeMap<(i64, u8), Vec<u8>> = BTreeMap::new();
    let mut total = 0;
    let mut bytes_total = 0;
    for (at, elem) in chosen.iter().zip(parallel(&chosen, |at| element_at(f, at))) {
        let mut elem = elem??;
        bytes_total += elem.len();
        if bytes_total > EXCERPT_LIMIT {
            return None;
        }
        let (_, track, _, tc_at) = block_fields(&elem)?;
        let (want, time) = targets[at];
        if track != want || time < 0 {
            return None;
        }
        // The cluster carries the time, so the block's own timecode is zero.
        elem[tc_at..tc_at + 2].copy_from_slice(&[0, 0]);
        groups.entry((time, 1)).or_default().extend(elem);
        total += 1;
    }
    // The first block of every track, from the first cluster: ffmpeg starts the file's times at the earliest of them.
    let first = index.first_cluster?;
    let (body, end) = cluster_body(f, first)?;
    let first_stamp = i64::try_from(cluster_stamp(f, body, end)?).ok()?;
    let mut firsts: Vec<u64> = Vec::new();
    let mut seen_tracks = BTreeSet::new();
    let mut at = body;
    while at < end && seen_tracks.len() < index.tracks.len() {
        let (id, next, found, _) = probe(f, at)?;
        if (id == SIMPLE_BLOCK || id == BLOCK_GROUP) && seen_tracks.insert(found) {
            firsts.push(at);
        }
        at = next;
    }
    let chosen_set: BTreeSet<u64> = chosen.iter().copied().collect();
    let firsts: Vec<u64> = firsts.into_iter().filter(|a| !chosen_set.contains(a)).collect();
    for elem in parallel(&firsts, |at| element_at(f, at)) {
        let elem = elem??;
        bytes_total += elem.len();
        if bytes_total > EXCERPT_LIMIT {
            return None;
        }
        groups.entry((first_stamp, 0)).or_default().extend(elem);
    }
    // The file: the header, then a Segment with Info, every TrackEntry body, and the clusters in time order.
    let mut segment = Vec::new();
    if let Some(info) = &index.info {
        put(&mut segment, INFO, info);
    }
    let mut tracks = Vec::new();
    for t in &index.tracks {
        put(&mut tracks, TRACK_ENTRY, &t.body);
    }
    put(&mut segment, TRACKS, &tracks);
    // The fonts an ASS track is drawn with, a few megabytes. Without them it is drawn with others.
    let fonts = index.attachments_at.and_then(|at| head(f, at)).filter(|&(id, size, _)| id == ATTACHMENTS && size < ELEMENT_LIMIT);
    if let Some(fonts) = fonts.filter(|_| fonts_too).and_then(|(_, size, body)| pread(f, body, size as usize)) {
        put(&mut segment, ATTACHMENTS, &fonts);
    }
    for ((stamp, _), elems) in &groups {
        let mut body = Vec::new();
        put(&mut body, TIMESTAMP, &u64::try_from(*stamp).ok()?.to_be_bytes());
        body.extend(elems);
        put(&mut segment, CLUSTER, &body);
    }
    let mut file_bytes = index.header.clone();
    put(&mut file_bytes, SEGMENT, &segment);
    std::fs::write(out, &file_bytes).ok()?;
    Some(Excerpt {
        streams: passed.iter().map(|p| p.0).collect(),
        blocks: total,
        by_writer,
    })
}

#[cfg(test)]
mod library {
    use super::*;

    /// Why the index of `file` does not give its text subtitles; None when it does. `read`: the blocks are read too.
    fn refused(file: &Path, read: bool) -> Option<String> {
        let Some(index) = Index::open(file) else { return Some("the header does not parse".into()) };
        let texts: Vec<(u32, &Track)> = index
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == SUBTITLE && t.body.windows(6).any(|w| w == b"S_TEXT"))
            .map(|(n, t)| (n as u32, t))
            .collect();
        if texts.is_empty() {
            return None;
        }
        let Some(cues) = &index.cues else { return Some("no Cues".into()) };
        let Some(counts) = frames(&index) else { return Some("the Tags do not parse".into()) };
        for (stream, track) in texts {
            let places: BTreeSet<(Option<u64>, Option<u64>)> = children(cues)
                .filter(|c| c.0 == CUE_POINT)
                .flat_map(|c| children(c.1).filter(|p| p.0 == CUE_TRACK_POSITIONS))
                .filter(|p| child(p.1, CUE_TRACK) == Some(track.number))
                .map(|p| (child(p.1, CUE_CLUSTER_POSITION), child(p.1, CUE_RELATIVE_POSITION)))
                .collect();
            let found = places.len() as u64;
            let declared = track.uid.and_then(|uid| counts.get(&uid));
            if found == 0 && declared.is_none_or(|d| !d.contains(&0)) {
                return Some(format!("no cue for a subtitle, written by {}", index.writer));
            }
            if declared.is_some_and(|d| !d.contains(&found)) {
                return Some(format!("{found} cues, {declared:?} declared, written by {}", index.writer));
            }
            let out = std::env::temp_dir().join("library.mkv");
            if read && excerpt(file, &[stream], &out, Some(stream), true).is_none() {
                return Some(format!("accepted but not read, written by {}", index.writer));
            }
        }
        None
    }

    /// The films of `LISTE`, one path a line, `+` before those whose blocks are read too.
    #[test]
    #[ignore = "reads a library: LISTE=files.txt cargo test -p larafin-matroska every_index -- --ignored --nocapture"]
    fn every_index_gives_its_subtitles() {
        let list = std::fs::read_to_string(std::env::var("LISTE").unwrap()).unwrap();
        let (mut files, mut kinds) = (0, BTreeMap::<String, (usize, String)>::new());
        for line in list.lines() {
            let path = line.trim_start_matches('+');
            files += 1;
            if let Some(why) = refused(Path::new(path), line.starts_with('+')) {
                let kind = kinds.entry(why).or_insert((0, path.to_owned()));
                kind.0 += 1;
            }
        }
        println!("{files} files, {} refused", kinds.values().map(|k| k.0).sum::<usize>());
        for (why, (n, example)) in kinds {
            println!("{n} x {why} | {example}");
        }
    }
}

#[cfg(test)]
mod tests;
