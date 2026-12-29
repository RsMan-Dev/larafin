use larafin_db::Item;

/// The options every transcode of the item shares: its first audio stream's channels, which the channel and bit rate limits follow.
pub(crate) fn input_options(item: &Item) -> larafin_hls::Options {
    let input_channels = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Audio")).and_then(|s| s.channels);
    larafin_hls::Options { input_channels, ..Default::default() }
}
