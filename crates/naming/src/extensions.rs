//! File extensions that make a path a video file, a stub or an audio file.

use std::path::Path;

/// True when the extension of `path` is in `exts` (entries keep their dot, e.g. ".mkv").
pub(crate) fn has_extension(path: &str, exts: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| x.trim_start_matches('.').eq_ignore_ascii_case(e)))
}

pub(crate) fn is_audio_file(path: &str) -> bool {
    has_extension(path, AUDIO_FILE_EXTENSIONS)
}

pub(crate) const VIDEO_FILE_EXTENSIONS: &[&str] = &[
    ".001", ".3g2", ".3gp", ".amv", ".asf", ".asx", ".avi", ".bin", ".bivx", ".divx", ".dv", ".dvr-ms", ".f4v", ".fli",
    ".flv", ".ifo", ".img", ".iso", ".m2t", ".m2ts", ".m2v", ".m4v", ".mkv", ".mk3d", ".mov", ".mp4", ".mpe", ".mpeg",
    ".mpg", ".mts", ".mxf", ".nrg", ".nsv", ".nuv", ".ogm", ".ogv", ".pva", ".qt", ".rec", ".rm", ".rmvb", ".strm",
    ".svq3", ".tp", ".ts", ".ty", ".viv", ".vob", ".vp3", ".webm", ".wmv", ".wtv", ".xvid",
];

pub(crate) const STUB_FILE_EXTENSIONS: &[&str] = &[".disc"];

pub(crate) const AUDIO_FILE_EXTENSIONS: &[&str] = &[
    ".669", ".3gp", ".aa", ".aac", ".aax", ".ac3", ".act", ".adp", ".adplug", ".adx", ".afc", ".amf", ".aif", ".aifc",
    ".aiff", ".alac", ".amr", ".ape", ".ast", ".au", ".awb", ".cda", ".cue", ".dmf", ".dsf", ".dsm", ".dsp", ".dts",
    ".dvf", ".eac3", ".ec3", ".far", ".flac", ".gdm", ".gsm", ".gym", ".hps", ".imf", ".it", ".m15", ".m4a", ".m4b",
    ".mac", ".med", ".mka", ".mmf", ".mod", ".mogg", ".mp2", ".mp3", ".mpa", ".mpc", ".mpp", ".mp+", ".msv", ".nmf",
    ".nsf", ".nsv", ".oga", ".ogg", ".okt", ".opus", ".pls", ".ra", ".rf64", ".rm", ".s3m", ".sfx", ".shn", ".sid",
    ".stm", ".strm", ".ult", ".uni", ".vox", ".wav", ".wma", ".wv", ".xm", ".xsp", ".ymf",
];

#[cfg(test)]
mod tests;
