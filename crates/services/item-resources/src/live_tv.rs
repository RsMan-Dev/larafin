//! The logo tag of a channel: a short hash of its logo address, which `images` serves.

use sha2::{Digest, Sha256};

/// A short tag for a logo address; `images::item` serves the logo for it.
pub fn logo_tag(logo: &str) -> String {
    hex::encode(&Sha256::digest(logo)[..8])
}
