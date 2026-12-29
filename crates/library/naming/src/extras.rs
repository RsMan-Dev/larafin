//! Bonus features that Jellyfin recognises by file name, suffix or folder: trailers, samples, scenes and the like.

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
