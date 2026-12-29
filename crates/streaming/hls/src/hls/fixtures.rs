pub(crate) fn media_of(streams: Vec<larafin_db::MediaStream>) -> larafin_db::Media {
    larafin_db::Media { container: Some("mkv".to_owned()), streams, ..Default::default() }
}

/// A source track of `codec`, `channels` wide at `sample_rate`.
pub(crate) fn source(codec: &str, channels: i64, sample_rate: i64) -> larafin_db::MediaStream {
    larafin_db::MediaStream {
        kind: "Audio".to_owned(),
        codec: Some(codec.to_owned()),
        channels: Some(channels),
        sample_rate: Some(sample_rate),
        ..Default::default()
    }
}

/// Full-rate audio of a TrueHD 7.1 source, planned for `codecs` as the client asks it.
pub(crate) fn truehd_plan(codecs: &str, copy: Option<bool>) -> super::Plan {
    let media = media_of(vec![source("truehd", 8, 48_000)]);
    let asked = super::Output {
        audio_codec: Some(codecs.to_owned()),
        allow_audio_stream_copy: copy,
        ..Default::default()
    };
    super::planned_media(Some(&media), &asked, &crate::hardware::Options::default())
}
