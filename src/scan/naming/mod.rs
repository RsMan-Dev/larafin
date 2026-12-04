//! Naming rules shared by the video, TV and audio parsers: the tables of Jellyfin's `NamingOptions`.

use std::path::Path;
use std::sync::LazyLock;

use fancy_regex::Regex;

pub mod audio;
pub mod stack;
pub mod tv;
pub mod video;

use ExtraRuleKind::*;
use ExtraType::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraType {
    Trailer,
    ThemeVideo,
    ThemeSong,
    BehindTheScenes,
    DeletedScene,
    Interview,
    Scene,
    Sample,
    Short,
    Featurette,
    Clip,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtraRuleKind {
    Suffix,
    Filename,
    DirectoryName,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtraRule {
    pub extra_type: ExtraType,
    pub kind: ExtraRuleKind,
    pub token: &'static str,
    pub audio: bool,
}

#[derive(Debug)]
pub struct StackRule {
    pub regex: Regex,
    pub numerical: bool,
}

#[derive(Debug)]
pub struct EpisodeExpression {
    pub regex: Regex,
    pub by_date: bool,
    pub optimistic: bool,
    pub named: bool,
    pub absolute_numbers: bool,
    pub date_formats: &'static [&'static str],
}

impl EpisodeExpression {
    pub fn new(pattern: &str) -> Self {
        Self {
            regex: compile(pattern),
            by_date: false,
            optimistic: false,
            named: false,
            absolute_numbers: true,
            date_formats: &[],
        }
    }
}

/// Jellyfin's regexes are all case-insensitive.
fn compile(pattern: &str) -> Regex {
    Regex::new(&format!("(?i){pattern}")).expect(pattern)
}

fn named(pattern: &str) -> EpisodeExpression {
    EpisodeExpression {
        named: true,
        ..EpisodeExpression::new(pattern)
    }
}

fn optimistic(pattern: &str) -> EpisodeExpression {
    EpisodeExpression {
        optimistic: true,
        ..named(pattern)
    }
}

/// True when the extension of `path` is in `exts` (entries keep their dot, e.g. ".mkv").
fn has_extension(path: &str, exts: &[&str]) -> bool {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| exts.iter().any(|x| x.trim_start_matches('.').eq_ignore_ascii_case(e)))
}

pub fn is_audio_file(path: &str) -> bool {
    has_extension(path, AUDIO_FILE_EXTENSIONS)
}

pub const VIDEO_FILE_EXTENSIONS: &[&str] = &[
    ".001", ".3g2", ".3gp", ".amv", ".asf", ".asx", ".avi", ".bin", ".bivx", ".divx", ".dv", ".dvr-ms", ".f4v", ".fli",
    ".flv", ".ifo", ".img", ".iso", ".m2t", ".m2ts", ".m2v", ".m4v", ".mkv", ".mk3d", ".mov", ".mp4", ".mpe", ".mpeg",
    ".mpg", ".mts", ".mxf", ".nrg", ".nsv", ".nuv", ".ogm", ".ogv", ".pva", ".qt", ".rec", ".rm", ".rmvb", ".strm",
    ".svq3", ".tp", ".ts", ".ty", ".viv", ".vob", ".vp3", ".webm", ".wmv", ".wtv", ".xvid",
];

pub const VIDEO_FLAG_DELIMITERS: &[char] = &['(', ')', '-', '.', '_', '[', ']'];

pub const STUB_FILE_EXTENSIONS: &[&str] = &[".disc"];

/// (stub type, token) pairs, in rule order.
pub const STUB_TYPES: &[(&str, &str)] = &[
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
pub const FORMAT_3D_RULES: &[(Option<&str>, &str)] = &[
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

pub static VIDEO_FILE_STACKING_RULES: LazyLock<Vec<StackRule>> = LazyLock::new(|| {
    vec![
        StackRule {
            regex: compile(
                r"^(?<filename>.*?)(?:(?<=[\]\)\}])|[ _.-]+)[\(\[]?(?<parttype>cd|dvd|part|pt|dis[ck])[ _.-]*(?<number>[0-9]+)[\)\]]?(?:\.[^.]+)?$",
            ),
            numerical: true,
        },
        StackRule {
            regex: compile(
                r"^(?<filename>.*?)(?:(?<=[\]\)\}])|[ _.-]+)[\(\[]?(?<parttype>cd|dvd|part|pt|dis[ck])[ _.-]*(?<number>[a-d])[\)\]]?(?:\.[^.]+)?$",
            ),
            numerical: false,
        },
    ]
});

pub static CLEAN_DATE_TIMES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(.+[^_,\.\(\)\[\]\-])[_\.\(\)\[\]\-](19[0-9]{2}|20[0-9]{2})(?![0-9]+|\W[0-9]{2}\W[0-9]{2})([ _,\.\(\)\[\]\-][^0-9]|).*(19[0-9]{2}|20[0-9]{2})*",
        r"(.+[^_,\.\(\)\[\]\-])[ _\.\(\)\[\]\-]+(19[0-9]{2}|20[0-9]{2})(?![0-9]+|\W[0-9]{2}\W[0-9]{2})([ _,\.\(\)\[\]\-][^0-9]|).*(19[0-9]{2}|20[0-9]{2})*",
    ]
    .iter()
    .map(|p| compile(p))
    .collect()
});

pub static CLEAN_STRINGS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^\s*(?<cleaned>.+?)[ _,\.\(\)\[\]\-](3d|sbs|tab|hsbs|htab|mvc|HDR|HDC|UHD|UltraHD|4k|ac3|dts|custom|dc|divx|divx5|dsr|dsrip|dutch|dvd|dvdrip|dvdscr|dvdscreener|screener|dvdivx|cam|fragment|fs|hdtv|hdrip|hdtvrip|internal|limited|multi|subs|ntsc|ogg|ogm|pal|pdtv|proper|repack|rerip|retail|cd[1-9]|r5|bd5|bd|se|svcd|swedish|german|read.nfo|nfofix|unrated|ws|web-dl|telesync|ts|telecine|tc|brrip|bdrip|480p|480i|576p|576i|720p|720i|1080p|1080i|2160p|hrhd|hrhdtv|hddvd|bluray|blu-ray|x264|x265|h264|h265|xvid|xvidvd|xxx|www.www|AAC|DTS)(?=[ _,\.\(\)\[\]\-]|$)",
        r"^\s*(?<cleaned>.+?)((\s*\[[^\]]+\]\s*)+)(\.[^\s]+)?$",
        r"^\s*(?<cleaned>.+?)\WE[0-9]+(-|~)E?[0-9]+(\W|$)",
        r"^\s*\[[^\]]+\](?!\.\w+$)\s*(?<cleaned>.+)",
        r"^\s*(?<cleaned>.+?)\s+-\s+[0-9]+\s*$",
        r"^\s*(?<cleaned>.+?)(([-._ ](trailer|sample))|-(scene|clip|behindthescenes|deleted|deletedscene|featurette|short|interview|other|extra))$",
    ]
    .iter()
    .map(|p| compile(p))
    .collect()
});

pub const ALBUM_STACKING_PREFIXES: &[&str] = &["cd", "digital media", "disc", "disk", "vol", "volume", "part", "act"];

pub const ARTIST_SUBFOLDERS: &[&str] = &[
    "albums",
    "broadcasts",
    "bootlegs",
    "compilations",
    "dj-mixes",
    "eps",
    "live",
    "mixtapes",
    "others",
    "remixes",
    "singles",
    "soundtracks",
    "spokenwords",
    "streets",
];

pub const AUDIO_FILE_EXTENSIONS: &[&str] = &[
    ".669", ".3gp", ".aa", ".aac", ".aax", ".ac3", ".act", ".adp", ".adplug", ".adx", ".afc", ".amf", ".aif", ".aifc",
    ".aiff", ".alac", ".amr", ".ape", ".ast", ".au", ".awb", ".cda", ".cue", ".dmf", ".dsf", ".dsm", ".dsp", ".dts",
    ".dvf", ".eac3", ".ec3", ".far", ".flac", ".gdm", ".gsm", ".gym", ".hps", ".imf", ".it", ".m15", ".m4a", ".m4b",
    ".mac", ".med", ".mka", ".mmf", ".mod", ".mogg", ".mp2", ".mp3", ".mpa", ".mpc", ".mpp", ".mp+", ".msv", ".nmf",
    ".nsf", ".nsv", ".oga", ".ogg", ".okt", ".opus", ".pls", ".ra", ".rf64", ".rm", ".s3m", ".sfx", ".shn", ".sid",
    ".stm", ".strm", ".ult", ".uni", ".vox", ".wav", ".wma", ".wv", ".xm", ".xsp", ".ymf",
];

pub static EPISODE_EXPRESSIONS: LazyLock<Vec<EpisodeExpression>> = LazyLock::new(|| {
    vec![
        // Kodi standard naming
        named(
            r".*(\\|/)(?<seriesname>((?![Ss]([0-9]+)[\]\[ ._-]*[Ee]([0-9]+))[^\\/])*)?[Ss](?<seasonnumber>[0-9]+)[\]\[ ._-]*[Ee](?<epnumber>[0-9]+)([^\\/]*)$",
        ),
        EpisodeExpression::new(r"[\._ -]()[Ee][Pp]_?([0-9]+)([^\\/]*)$"),
        EpisodeExpression::new(r"[^\\/]*?()\.?[Ee]([0-9]+)\.([^\\/]*)$"),
        EpisodeExpression {
            by_date: true,
            date_formats: &["yyyy.MM.dd", "yyyy-MM-dd", "yyyy_MM_dd", "yyyy MM dd"],
            ..EpisodeExpression::new(r"(?<year>[0-9]{4})[._ -](?<month>[0-9]{2})[._ -](?<day>[0-9]{2})")
        },
        EpisodeExpression {
            by_date: true,
            date_formats: &["dd.MM.yyyy", "dd-MM-yyyy", "dd_MM_yyyy", "dd MM yyyy"],
            ..EpisodeExpression::new(r"(?<day>[0-9]{2})[._ -](?<month>[0-9]{2})[._ -](?<year>[0-9]{4})")
        },
        // Not a Kodi rule, but the expression below causes false episode numbers for "Title Season X Episode X" names
        named(
            r".*[\\/]((?<seriesname>[^\\/]+?)\s)?[Ss](?:eason)?\s*(?<seasonnumber>[0-9]+)\s+[Ee](?:pisode)?\s*(?<epnumber>[0-9]+).*$",
        ),
        // Not a Kodi rule either: "Foo Bar 889". Names carrying an SxxEyy marker are left to the Kodi expression above.
        named(
            r".*[\\/](?![Ee]pisode)(?![^\\/]*[Ss][0-9]+[\]\[ ._-]*[Ee][0-9]+)(?<seriesname>[\w\s]+?)\s(?<epnumber>[0-9]{1,4})(-(?<endingepnumber>[0-9]{2,4}))*[^\\/x]*$",
        ),
        EpisodeExpression::new(r"[\\/._ \[\(-]([0-9]+)x([0-9]+(?:(?:[a-i]|\.[1-9])(?![0-9]))?)([^\\/]*)$"),
        // [bar] Foo - 1 [baz]
        named(r".*[\\/]?.*?(\[.*?\])+.*?(?<seriesname>[-\w\s]+?)[\s_]*-[\s_]*(?<epnumber>[0-9]+).*$"),
        // "Name - 101.mkv", "Name - 101 [720p].mkv", "Name - 101 (2020).mkv"
        named(
            r".*[\\/](?<seriesname>[^\\/]+?)[\s_]+-[\s_]+(?<epnumber>[0-9]+)[\s_]*(?:\[.*?\]|\(.*?\))*[\s_]*(?:\.\w+)?$",
        ),
        // "/server/anything_102.mp4", "/server/anything_1996.11.14.mp4"
        EpisodeExpression {
            absolute_numbers: false,
            ..optimistic(
                r"[\\/._ -](?<seriesname>(?![0-9]+[0-9][0-9])([^\\/_])*)[\\/._ -](?<seasonnumber>[0-9]+)(?<epnumber>[0-9][0-9](?:(?:[a-i]|\.[1-9])(?![0-9]))?)([._ -][^\\/]*)$",
            )
        },
        EpisodeExpression::new(r"[/._ -]p(?:ar)?t[_. -]()([ivx]+|[0-9]+)([._ -][^/]*)$"),
        // End of the Kodi standard naming
        named(r"[Ee]pisode (?<epnumber>[0-9]+)(-(?<endingepnumber>[0-9]+))?[^\\/]*$"),
        named(r".*(\\|/)[sS]?(?<seasonnumber>[0-9]+)[xX](?<epnumber>[0-9]+)[^\\/]*$"),
        named(r".*(\\|/)[sS](?<seasonnumber>[0-9]+)[x,X]?[eE](?<epnumber>[0-9]+)[^\\/]*$"),
        named(
            r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]+))[^\\/]*$",
        ),
        named(r".*(\\|/)(?<seriesname>[^\\/]*)[sS](?<seasonnumber>[0-9]{1,4})[xX\.]?[eE](?<epnumber>[0-9]+)[^\\/]*$"),
        // "01.avi"
        optimistic(r".*[\\/](?<epnumber>[0-9]+)(-(?<endingepnumber>[0-9]+))*\.\w+$"),
        // "1-12 episode title"
        EpisodeExpression::new(r"([0-9]+)-([0-9]+)"),
        // "01 - blah.avi", "01-blah.avi"
        optimistic(r".*(\\|/)(?<epnumber>[0-9]{1,3})(-(?<endingepnumber>[0-9]{2,3}))*\s?-\s?[^\\/]*$"),
        // "01.blah.avi"
        optimistic(r".*(\\|/)(?<epnumber>[0-9]{1,3})(-(?<endingepnumber>[0-9]{2,3}))*\.[^\\/]+$"),
        // "blah - 01.avi", "blah 2 - 01 blah", "blah - 01 - blah.avi"
        optimistic(r".*[\\/][^\\/]* - (?<epnumber>[0-9]{1,3})(-(?<endingepnumber>[0-9]{2,3}))*[^\\/]*$"),
        // "Season 1/01 episode title.avi"
        optimistic(r"[Ss]eason[\._ ](?<seasonnumber>[0-9]+)[\\/](?<epnumber>[0-9]{1,3})([^\\/]*)$"),
        // "the show/season 1", "the show/s01"
        named(r"(.*(\\|/))*(?<seriesname>.+)/[Ss](eason)?[\. _\-]*(?<seasonnumber>[0-9]+)"),
        // "the show S01", "the show season 1"
        named(r"(.*(\\|/))*(?<seriesname>.+)[\. _\-]+[sS](eason)?[\. _\-]*(?<seasonnumber>[0-9]+)"),
        // "[Group][Series Name][21][1080p][FLAC][HASH]", "[Group] Series Name [04][BDRIP]"
        named(r"(?:\[(?:[^\]]+)\]\s*)?(?<seriesname>\[[^\]]+\]|[^\[\]]+)\s*\[(?<epnumber>[0-9]+)\]"),
    ]
});

pub static MULTIPLE_EPISODE_EXPRESSIONS: LazyLock<Vec<EpisodeExpression>> = LazyLock::new(|| {
    [
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})((-| - )[0-9]{1,4}[eExX](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})((-| - )[0-9]{1,4}[xX][eE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})((-| - )?[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)[sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3})(-[xE]?[eE]?(?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))((-| - )[0-9]{1,4}[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))((-| - )[0-9]{1,4}[xX][eE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))((-| - )?[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>((?![sS]?[0-9]{1,4}[xX][0-9]{1,3})[^\\/])*)?([sS]?(?<seasonnumber>[0-9]{1,4})[xX](?<epnumber>[0-9]{1,3}))(-[xX]?[eE]?(?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>[^\\/]*)[sS](?<seasonnumber>[0-9]{1,4})[xX\.]?[eE](?<epnumber>[0-9]{1,3})((-| - )?[xXeE](?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
        r".*(\\|/)(?<seriesname>[^\\/]*)[sS](?<seasonnumber>[0-9]{1,4})[xX\.]?[eE](?<epnumber>[0-9]{1,3})(-[xX]?[eE]?(?<endingepnumber>[0-9]{1,3}))+[^\\/]*$",
    ]
    .into_iter()
    .map(named)
    .collect()
});

pub const EXTRA_RULES: &[ExtraRule] = &[
    ExtraRule {
        extra_type: Trailer,
        kind: DirectoryName,
        token: "trailers",
        audio: false,
    },
    ExtraRule {
        extra_type: ThemeVideo,
        kind: DirectoryName,
        token: "backdrops",
        audio: false,
    },
    ExtraRule {
        extra_type: ThemeSong,
        kind: DirectoryName,
        token: "theme-music",
        audio: true,
    },
    ExtraRule {
        extra_type: BehindTheScenes,
        kind: DirectoryName,
        token: "behind the scenes",
        audio: false,
    },
    ExtraRule {
        extra_type: DeletedScene,
        kind: DirectoryName,
        token: "deleted scenes",
        audio: false,
    },
    ExtraRule {
        extra_type: Interview,
        kind: DirectoryName,
        token: "interviews",
        audio: false,
    },
    ExtraRule {
        extra_type: Scene,
        kind: DirectoryName,
        token: "scenes",
        audio: false,
    },
    ExtraRule {
        extra_type: Sample,
        kind: DirectoryName,
        token: "samples",
        audio: false,
    },
    ExtraRule {
        extra_type: Sample,
        kind: DirectoryName,
        token: "sample",
        audio: false,
    },
    ExtraRule {
        extra_type: Short,
        kind: DirectoryName,
        token: "shorts",
        audio: false,
    },
    ExtraRule {
        extra_type: Featurette,
        kind: DirectoryName,
        token: "featurettes",
        audio: false,
    },
    ExtraRule {
        extra_type: Unknown,
        kind: DirectoryName,
        token: "extras",
        audio: false,
    },
    ExtraRule {
        extra_type: Unknown,
        kind: DirectoryName,
        token: "extra",
        audio: false,
    },
    ExtraRule {
        extra_type: Unknown,
        kind: DirectoryName,
        token: "other",
        audio: false,
    },
    ExtraRule {
        extra_type: Clip,
        kind: DirectoryName,
        token: "clips",
        audio: false,
    },
    ExtraRule {
        extra_type: Trailer,
        kind: Filename,
        token: "trailer",
        audio: false,
    },
    ExtraRule {
        extra_type: Sample,
        kind: Filename,
        token: "sample",
        audio: false,
    },
    ExtraRule {
        extra_type: ThemeSong,
        kind: Filename,
        token: "theme",
        audio: true,
    },
    ExtraRule {
        extra_type: Trailer,
        kind: Suffix,
        token: "-trailer",
        audio: false,
    },
    ExtraRule {
        extra_type: Trailer,
        kind: Suffix,
        token: ".trailer",
        audio: false,
    },
    ExtraRule {
        extra_type: Trailer,
        kind: Suffix,
        token: "_trailer",
        audio: false,
    },
    ExtraRule {
        extra_type: Trailer,
        kind: Suffix,
        token: "- trailer",
        audio: false,
    },
    ExtraRule {
        extra_type: Sample,
        kind: Suffix,
        token: "-sample",
        audio: false,
    },
    ExtraRule {
        extra_type: Sample,
        kind: Suffix,
        token: ".sample",
        audio: false,
    },
    ExtraRule {
        extra_type: Sample,
        kind: Suffix,
        token: "_sample",
        audio: false,
    },
    ExtraRule {
        extra_type: Sample,
        kind: Suffix,
        token: "- sample",
        audio: false,
    },
    ExtraRule {
        extra_type: Scene,
        kind: Suffix,
        token: "-scene",
        audio: false,
    },
    ExtraRule {
        extra_type: Clip,
        kind: Suffix,
        token: "-clip",
        audio: false,
    },
    ExtraRule {
        extra_type: Interview,
        kind: Suffix,
        token: "-interview",
        audio: false,
    },
    ExtraRule {
        extra_type: BehindTheScenes,
        kind: Suffix,
        token: "-behindthescenes",
        audio: false,
    },
    ExtraRule {
        extra_type: DeletedScene,
        kind: Suffix,
        token: "-deleted",
        audio: false,
    },
    ExtraRule {
        extra_type: DeletedScene,
        kind: Suffix,
        token: "-deletedscene",
        audio: false,
    },
    ExtraRule {
        extra_type: Featurette,
        kind: Suffix,
        token: "-featurette",
        audio: false,
    },
    ExtraRule {
        extra_type: Short,
        kind: Suffix,
        token: "-short",
        audio: false,
    },
    ExtraRule {
        extra_type: Unknown,
        kind: Suffix,
        token: "-extra",
        audio: false,
    },
    ExtraRule {
        extra_type: Unknown,
        kind: Suffix,
        token: "-other",
        audio: false,
    },
];
