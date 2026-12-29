//! Tokens of a video file name that mark its 3D format or its stub type.

pub(crate) const VIDEO_FLAG_DELIMITERS: &[char] = &['(', ')', '-', '.', '_', '[', ']'];

/// (stub type, token) pairs, in rule order.
pub(crate) const STUB_TYPES: &[(&str, &str)] = &[
    ("dvd", "dvd"),
    ("hddvd", "hddvd"),
    ("bluray", "bluray"),
    ("bluray", "brrip"),
    ("bluray", "bd25"),
    ("bluray", "bd50"),
    ("vhs", "vhs"),
    ("tv", "HDTV"),
    ("tv", "PDTV"),
    ("tv", "DSR"),
];

/// (preceding token, token) pairs; a rule without preceding token matches the token anywhere.
pub(crate) const FORMAT_3D_RULES: &[(Option<&str>, &str)] = &[
    (Some("3d"), "hsbs"),
    (Some("3d"), "sbs"),
    (Some("3d"), "htab"),
    (Some("3d"), "tab"),
    (None, "fsbs"),
    (None, "hsbs"),
    (None, "sbs"),
    (None, "ftab"),
    (None, "htab"),
    (None, "tab"),
    (None, "sbs3d"),
    (None, "mvc"),
];
