use std::path::Path;

use laravel::container::Inject;
use larafin_db::Item;
use larafin_link::Links;
use larafin_settings::Transcoding;
use larafin_timing::Timing;

use super::drawn::{Drawn, drawn_track};
use super::pacing::{READ_RATE, ahead_delay, burst, paced};
use crate::hls::{Cut, Output, Plan, runtime_of};
use crate::job::{Jobs, Made};
use crate::live::Runs;

/// Segment `n` of a transcoded `plan`: from the run of its stream that gets there, else from a new run (`job::segment`).
/// `speed_key` is the plan as chosen, before its speed level: the run is lightened under that key when below real time.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn transcode(
    transcoding: &Transcoding,
    dir: &str,
    item: &Item,
    plan: &Plan,
    speed_key: &str,
    cuts: &[Cut],
    n: i64,
    output: &Output,
    timing: &mut Timing,
    links: &Inject<Links>,
) -> laravel::Result<crate::job::Made> {
    let jobs = laravel::resolve::<Jobs>().await?;
    let runs = laravel::resolve::<Runs>().await?;
    let file = item.local_path()?;
    let options = crate::hardware::options().await?;
    timing.mark("options_transcode");
    let drawn = drawn_track(jobs, &transcoding.ffmpeg, &file, item.id, plan).await;
    let late = matches!(drawn, Drawn::Late);
    let mut changed = plan.clone();
    match (drawn, changed.burn.as_mut()) {
        (Drawn::Read(key), Some((track, _))) => (track.is_external, track.uploaded, track.path) = (true, true, Some(key)),
        (Drawn::Late, _) => changed.burn = None,
        _ => {}
    }
    let plan = &changed;
    // Without its subtitle, a segment is kept apart: the next playback has it drawn.
    let bare = format!("{dir}-bare");
    let dir = if late { bare.as_str() } else { dir };
    timing.mark("burnt_track");
    let climb = (!plan.copy_video && !plan.video.hardware()).then(|| crate::speed::Climb {
        item: item.id,
        plan_key: speed_key.to_owned(),
        fmp4: plan.fmp4,
    });
    // TranscodingThrottler: when the admin enabled it, a run of five minutes or more pauses while it is ahead of the player by
    // their delay. Otherwise a run for a device that encodes its video stays a few segments ahead (`ahead_delay`), so it
    // does not encode the whole film while the player has what it needs.
    let throttle = if options.enable_throttling {
        let runtime = runtime_of(item.media_data().and_then(|m| m.duration_ticks), item.runtime_seconds).unwrap_or_default();
        (runtime >= 300.0).then(|| options.throttle_delay_seconds.max(60) as f64)
    } else {
        (output.device_id.is_some() && !plan.copy_video).then(|| ahead_delay(plan.segment_ms as f64 / 1000.0))
    };
    let pace = output
        .device_id
        .as_deref()
        .filter(|_| !plan.copy_video)
        .map(|device| burst(plan.segment_ms as f64 / 1000.0, links.reserve(device), links.fills_to(device)));
    let pace = |args: Vec<std::ffi::OsString>| match pace {
        Some(burst) => paced(args, burst),
        None => args,
    };
    let owner = crate::job::Owner {
        device: output.device_id.clone(),
        session: output.play_session_id.clone(),
    };
    let ext = if plan.fmp4 { "mp4" } else { "ts" };
    let length = plan.segment_ms as f64 / 1000.0;
    // TranscodingTempPath empty: the transcode dir; else an `hls` folder under it, so the clearing never reaches the path itself.
    let root = match options.transcoding_temp_path.as_deref().filter(|p| !p.is_empty()) {
        Some(temp) => Path::new(temp).join("hls"),
        None => Path::new(&transcoding.transcode_dir).to_path_buf(),
    };
    let drawable = plan.burn.as_ref().is_none_or(|(track, rank)| !crate::hls::text(track) || crate::args::drawn(&file, track, *rank).is_ok());
    let media = item.media_data();
    let source = media.and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
    let whole = media.and_then(|m| larafin_item_resources::container_bitrate(item, m));
    let known = output.device_id.is_some() || output.play_session_id.is_some();
    let setting = crate::live::Setting::of(plan, source, whole).filter(|_| drawable && known && !transcoding.live_encoder.is_empty() && runs.takes(item.id));
    // The fMP4 header (-1) is the head of the first segment.
    let made = n.max(0);
    if let (Some((setting, stable)), Some(cut)) = (setting, cuts.get(made as usize)) {
        let reserve = output.device_id.as_deref().and_then(|device| links.reserve(device));
        let spec = crate::live::Spec {
            program: transcoding.live_encoder.clone(),
            // The libraries of the ffmpeg in use, beside it.
            libraries: Path::new(&transcoding.ffmpeg).with_file_name("lib"),
            item: item.id,
            file: file.clone(),
            setting,
            stable,
            dir: dir.to_owned(),
            start: cut.start,
            steps: crate::translate::ladder(item, output, &options).into_iter().map(|(_, size)| size).collect(),
            cuts: plan.keyed.then(|| cuts.iter().skip(made as usize).map(|cut| cut.start).collect()),
            length,
            burst: burst(length, reserve, output.device_id.as_deref().and_then(|device| links.fills_to(device))),
            read_rate: READ_RATE,
            payable: output.device_id.as_deref().and_then(|device| links.payable(device)),
            link: output.device_id.as_deref().and_then(|device| links.carries(device)),
            plan: plan.clone(),
        };
        if let Some((bytes, dir)) = crate::live::segment(&root, owner.clone(), spec, made, links.clone()).await? {
            timing.mark("live");
            return Ok(Made::Stored(bytes, dir));
        }
        if plan.video.hardware() && !plan.copy_video {
            return Ok(crate::job::Made::Failed("the encoder failed on the graphics card".to_owned()));
        }
    }
    // The encoder's run, if one was going, is taken over: one encoding per playback.
    runs.stop(&owner);
    let made = crate::job::segment(
        &root,
        dir,
        ext,
        plan.keyed,
        owner,
        n,
        length,
        throttle,
        climb,
        timing,
        |files, from| match (plan.copy_video, plan.keyed) {
            (true, _) => crate::args::copy_run(&transcoding.ffmpeg, &file, plan, cuts, from, files),
            (false, true) => crate::args::cut_run(&transcoding.ffmpeg, &file, plan, cuts, from, files).map(pace),
            (false, false) => crate::args::continuous(&transcoding.ffmpeg, &file, plan, cuts, from, files).map(pace),
        },
    )
    .await?;
    Ok(match made {
        Made::Segment(bytes) if late => Made::Stored(bytes, bare),
        made => made,
    })
}
