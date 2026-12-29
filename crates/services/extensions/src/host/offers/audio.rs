//! The audio fingerprint of a stretch of an item: what intro and credits matching compares, one point per 124 milliseconds.

use super::ffmpeg::{ffmpeg, file_of};
use crate::host::state::State;

/// Audio one `audio_fingerprint` call covers at most: an hour, far above an intro or credits search.
pub(crate) const MAX_AUDIO_SECONDS: f64 = 3_600.0;

impl State {
    pub(crate) async fn audio_fingerprint(&mut self, item: String, start_seconds: f64, end_seconds: f64) -> Result<Vec<u32>, String> {
        self.allow("media")?;
        if !(start_seconds.is_finite() && end_seconds.is_finite() && start_seconds >= 0.0 && end_seconds > start_seconds && end_seconds - start_seconds <= MAX_AUDIO_SECONDS) {
            return Err(format!("the window must start at 0 or later, end after it, and last at most {MAX_AUDIO_SECONDS} seconds"));
        }
        let (_, file) = file_of(&item).await?;
        fingerprint(start_seconds, end_seconds, &file).await
    }
}

/// The fingerprint of the first audio stream between two positions. Chromaprint's own muxer (jellyfin-ffmpeg has it) does
/// the work, so no video is decoded. It resamples to the 11 025 Hz Chromaprint works at; each point is 4 096 / 3 samples.
pub(crate) async fn fingerprint(start: f64, end: f64, file: &std::path::Path) -> Result<Vec<u32>, String> {
    let raw = ffmpeg(start, end, file, &["-map", "0:a:0", "-vn", "-sn", "-ac", "1", "-ar", "11025", "-f", "chromaprint", "-fp_format", "raw", "-"]).await?;
    Ok(raw.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect())
}

#[cfg(test)]
mod tests {
    use laravel::testing::prelude::*;
    use larafin_settings::Transcoding;

    fn app() -> Application {
        laravel::Application::configure().with_providers(|providers| { providers.add(larafin_settings::SettingsServiceProvider); }).replace_env(laravel::config::Env::default()).create()
    }

    /// A clip of `expression` (ffmpeg's aevalsrc, of t in seconds) written as a WAV file.
    fn clip(path: &std::path::Path, expression: &str, seconds: u32) {
        let status = std::process::Command::new(&laravel::config().section::<Transcoding>().ffmpeg)
            .args(["-loglevel", "error", "-y", "-f", "lavfi", "-i", &format!("aevalsrc='{expression}':s=44100:d={seconds}"), "-ac", "2"])
            .arg(path)
            .status()
            .unwrap();
        assert!(status.success());
    }

    /// Music that changes pitch every half second: the fingerprint has changing points to match, and no period to alias.
    const THEME: &str = "sin(2*PI*(220+9*floor(tau*2))*tau)*0.5";

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("larafin-fp-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[laravel::test(app = app)]
    async fn a_clip_fingerprints_one_point_every_124_milliseconds() {
        let dir = dir("count");
        let file = dir.join("theme.wav");
        clip(&file, &THEME.replace("tau", "t"), 30);
        let points = super::fingerprint(0.0, 30.0, &file).await.unwrap();
        // 4 096 / 3 samples at 11 025 Hz, and about 21.5 points lost at the start (ffmpeg's muxer): 30 s make 221 points.
        let expected = 30.0 / (4096.0 / 3.0 / 11_025.0) - 21.5;
        assert!((points.len() as f64 - expected).abs() < 1.5, "{} points, expected about {expected}", points.len());
        assert!(points.iter().any(|&p| p != points[0]), "a tone has changing points");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[laravel::test(app = app)]
    async fn two_episodes_sharing_a_theme_agree_at_its_offset() {
        let dir = dir("offset");
        // Episode A: 10 s of other music, then the theme; episode B: 25 s of other music, then the same theme.
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        clip(&a, &format!("if(lt(t,10),sin(2*PI*330*t)*0.5,{})", THEME.replace("tau", "(t-10)")), 40);
        clip(&b, &format!("if(lt(t,25),sin(2*PI*550*t)*0.5,{})", THEME.replace("tau", "(t-25)")), 55);
        let fa = super::fingerprint(0.0, 40.0, &a).await.unwrap();
        let fb = super::fingerprint(0.0, 55.0, &b).await.unwrap();
        // The offset at which the most points agree within 6 bits, as the extension's matcher counts them.
        let agree = |shift: usize| (0..fa.len().min(fb.len() - shift)).filter(|&i| (fa[i] ^ fb[i + shift]).count_ones() <= 6).count();
        let (shift, count) = (0..fb.len()).map(|s| (s, agree(s))).max_by_key(|&(_, c)| c).unwrap();
        let seconds = shift as f64 * (4096.0 / 3.0 / 11_025.0);
        // The theme is 15 s later in B: found to within a second, on about the 240 points of its 30 s.
        assert!((seconds - 15.0).abs() < 1.0, "best offset {seconds} s with {count} points agreeing");
        assert!(count >= 150, "{count} points agree");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
