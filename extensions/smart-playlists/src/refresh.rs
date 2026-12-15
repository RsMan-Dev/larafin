//! Brings a list's playlist in line with its rules, by additions and removals only.

use larafin_sdk::{LogLevel, host};
use serde::Serialize;

use crate::filter::{self, Candidate};
use crate::rules::{Def, Media};
use crate::{jellyfin, plan, store};

/// Entries per request, so a long list does not overflow the URL.
const CHUNK: usize = 100;

#[derive(Serialize)]
pub struct Outcome {
    pub added: usize,
    pub removed: usize,
}

pub fn one(user: &str, def: &Def) -> Result<Outcome, String> {
    one_of(user, def, jellyfin::items(user, def.media)?)
}

/// The refresh of one list against the library's items of its media type, read by the caller.
fn one_of(user: &str, def: &Def, library: Vec<Candidate>) -> Result<Outcome, String> {
    let wanted = filter::select(library, def, filter::today());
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
/// The library of a user's media type is read once for all of that user's lists of it.
pub fn each(keep: impl Fn(&str, &Def) -> bool) {
    let lists: Vec<(String, Def)> = store::all().into_iter().filter(|(user, def)| keep(user, def)).collect();
    let mut done: Vec<(String, Media)> = Vec::new();
    for (user, def) in &lists {
        if done.iter().any(|(u, m)| u == user && *m == def.media) {
            continue;
        }
        done.push((user.clone(), def.media));
        let library = jellyfin::items(user, def.media);
        for (_, other) in lists.iter().filter(|(u, d)| u == user && d.media == def.media) {
            let result = match &library {
                Ok(items) => one_of(user, other, items.clone()),
                Err(e) => Err(e.clone()),
            };
            if let Err(e) = result {
                host::log(LogLevel::Warn, &format!("refresh {}: {e}", other.id));
            }
        }
    }
}
