use std::ffi::OsString;

use laravel::cache;
use laravel::prelude::*;
use laravel::process::Process;
use serde::{Deserialize, Serialize};

/// What `ffmpeg -encoders`, `-filters` and `-hwaccels` list, as Jellyfin's `MediaEncoder` reads them at start.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub(crate) struct Caps {
    pub(crate) encoders: String,
    pub(crate) filters: String,
    pub(crate) hwaccels: String,
}

impl Caps {
    pub(crate) fn has(list: &str, name: &str) -> bool {
        list.split_whitespace().any(|w| w == name)
    }
}

/// The lists of `ffmpeg`, read once a day.
pub(crate) async fn caps(ffmpeg: &str) -> laravel::Result<Caps> {
    let ffmpeg = ffmpeg.to_owned();
    cache::store("memory")?
        .remember(&format!("hls.ffmpeg-caps.{ffmpeg}"), 1.days(), || async move {
            let mut lists = Vec::new();
            for flag in ["-encoders", "-filters", "-hwaccels"] {
                let run = Process::new([ffmpeg.as_str(), "-hide_banner", flag].map(OsString::from))
                    .timeout(30.seconds())
                    .run()
                    .await?;
                lists.push(run.output().into_owned());
            }
            let [encoders, filters, hwaccels] = <[String; 3]>::try_from(lists).unwrap_or_default();
            Ok(Caps {
                encoders,
                filters,
                hwaccels,
            })
        })
        .await
}
