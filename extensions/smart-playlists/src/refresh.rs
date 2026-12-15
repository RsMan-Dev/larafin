//! Brings a list's playlist in line with its rules, by additions and removals only.

use larafin_sdk::{LogLevel, host};
use serde::Serialize;

use crate::rules::Def;
use crate::{filter, jellyfin, plan, store};

/// Entries per request, so a long list does not overflow the URL.
const CHUNK: usize = 100;

#[derive(Serialize)]
pub struct Outcome {
    pub added: usize,
    pub removed: usize,
}

pub fn one(user: &str, def: &Def) -> Result<Outcome, String> {
    let wanted = filter::select(jellyfin::items(user, def.media)?, def, filter::today());
    let playlist = match store::playlist(user, &def.id) {
        Some(id) if jellyfin::exists(user, &id)? => id,
        _ => {
            let id = jellyfin::create(user, &def.name)?;
            store::set_playlist(user, &def.id, &id);
            id
        }
    };
    let (adds, removes) = plan::diff(&jellyfin::entries(user, &playlist)?, &wanted);
    for chunk in adds.chunks(CHUNK) {
        jellyfin::add(user, &playlist, chunk)?;
    }
    for chunk in removes.chunks(CHUNK) {
        jellyfin::remove(user, &playlist, chunk)?;
    }
    Ok(Outcome { added: adds.len(), removed: removes.len() })
}

/// Refreshes each list that `keep` selects, logging the failures: the scheduled task and the events.
pub fn each(keep: impl Fn(&str, &Def) -> bool) {
    for (user, def) in store::all() {
        if keep(&user, &def) {
            if let Err(e) = one(&user, &def) {
                host::log(LogLevel::Warn, &format!("refresh {}: {e}", def.id));
            }
        }
    }
}
