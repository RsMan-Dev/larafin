//! Recognises films, episodes, seasons, stacked parts, extras and albums from file paths alone, with Jellyfin's naming rules.

pub mod audio;
mod cleaning;
mod expressions;
mod extensions;
mod extras;
mod flags;
mod pattern;
pub mod stack;
mod stacking;
pub mod tv;
pub mod video;

pub use extras::{EXTRA_RULES, ExtraRuleKind};
pub use stacking::VIDEO_FILE_STACKING_RULES;
