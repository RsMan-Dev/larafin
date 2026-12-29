use larafin_db::Item;
use larafin_link::Links;

use super::boundaries::cuts;
use super::output::Output;
use super::planner::plan_view;
use crate::segment;

/// The VOD playlist of `item` for `output`, as Jellyfin writes it; `url(n, extension, ticks)` names segment `n`, -1 the
/// fMP4 header, with `ticks` the `runtimeTicks` and `actualSegmentLengthTicks` query Jellyfin's main playlist adds.
pub async fn playlist(
    ffprobe: &str,
    item: &Item,
    output: &Output,
    url: impl Fn(i64, &str, &str) -> String,
) -> laravel::Result<String> {
    let links = laravel::resolve::<Links>().await?;
    let plan = plan_view(&links, item, output, &crate::hardware::options().await?);
    // The drawn subtitle is read while the player loads the playlist: it is ready for the first segments, most often.
    if plan.burn.is_some() {
        let ffmpeg = laravel::config().section::<larafin_settings::Transcoding>().ffmpeg.clone();
        let jobs = laravel::resolve::<crate::job::Jobs>().await?;
        segment::drawn_track(jobs, &ffmpeg, &item.local_path()?, item.id, &plan).await;
    }
    let cuts = cuts(ffprobe, item, &plan).await?;
    let (ext, version) = if plan.fmp4 { ("mp4", 7) } else { ("ts", 3) };
    let target = cuts.iter().map(|c| c.end - c.start).fold(0.0, f64::max).ceil();
    let mut out = format!(
        "#EXTM3U\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-VERSION:{version}\n#EXT-X-TARGETDURATION:{target}\n#EXT-X-MEDIA-SEQUENCE:0\n"
    );
    // Every encoded segment starts on a key frame. Without the tag, ExoPlayer downloads the last segment again each time it
    // changes variant: a quarter of the bytes on a weak link.
    if !plan.copy_video {
        out += "#EXT-X-INDEPENDENT-SEGMENTS\n";
    }
    if plan.fmp4 {
        out += &format!("#EXT-X-MAP:URI=\"{}\"\n", url(-1, ext, "&runtimeTicks=0&actualSegmentLengthTicks=0"));
    }
    let mut runtime = 0i64;
    for (n, cut) in cuts.iter().enumerate() {
        let ticks = ((cut.end - cut.start) * 1e7) as i64;
        let query = format!("&runtimeTicks={runtime}&actualSegmentLengthTicks={ticks}");
        out += &format!("#EXTINF:{:.6}, nodesc\n{}\n", cut.end - cut.start, url(n as i64, ext, &query));
        runtime += ticks;
    }
    Ok(out + "#EXT-X-ENDLIST\n")
}
