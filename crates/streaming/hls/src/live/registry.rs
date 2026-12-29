use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use laravel::container::singleton;
use laravel::str::Uuid;
use larafin_turns::Turns;

use crate::job::Owner;
use super::run::Run;

/// The live encoder runs of this process, and what they decided: one run per player, the turns that order each player's
/// requests, the items made too slowly, and the items the encoder refused. A service: a turn is dropped where no application
/// context is, so it holds this through an `Arc`.
#[derive(Default)]
pub(crate) struct Runs {
    /// The run each player has.
    pub(crate) runs: Mutex<HashMap<String, Arc<Run>>>,
    /// One request at a time decides the run of a player.
    pub(crate) deciding: Arc<Turns>,
    /// The width an item was made too slowly at, until its playback ends: it is made at a smaller step.
    pub(crate) slowed: Mutex<HashMap<Uuid, i64>>,
    /// The items the encoder refused, failed on or made too slowly, until the server restarts: ffmpeg makes them.
    pub(crate) refused: Mutex<HashSet<Uuid>>,
}

#[singleton]
async fn runs() -> laravel::Result<Runs> {
    Ok(Runs::default())
}

pub(crate) fn player(owner: &Owner) -> String {
    owner.session.as_deref().or(owner.device.as_deref()).unwrap_or_default().to_owned()
}

impl Runs {
    /// Whether the encoder may make the item: it has not failed on it.
    pub(crate) fn takes(&self, item: Uuid) -> bool {
        !self.refused.lock().unwrap().contains(&item)
    }

    /// Whether the run of the player still has segments of an earlier setting to serve from segment `n` on: the rate decided
    /// last has not been tried on the link yet.
    pub(crate) fn settling(&self, owner: &Owner, n: i64) -> bool {
        let run = self.runs.lock().unwrap().get(&player(owner)).cloned();
        run.is_some_and(|run| {
            let state = run.state.lock().unwrap();
            state.ended.is_none() && state.timeline.last().is_some_and(|(from, ..)| *from > n)
        })
    }

    /// Drops `run` unless a newer one of the player took its place.
    pub(crate) fn forget(&self, player: &str, run: &Arc<Run>) {
        let mut runs = self.runs.lock().unwrap();
        if runs.get(player).is_some_and(|now| Arc::ptr_eq(now, run)) {
            runs.remove(player);
        }
    }

    fn held(&self, owner: &Owner) -> Vec<(String, Arc<Run>)> {
        self.runs.lock().unwrap().iter().filter(|(_, run)| owner.holds(&run.owner)).map(|(k, run)| (k.clone(), run.clone())).collect()
    }

    /// Ends the runs of `owner`.
    pub(crate) fn stop(&self, owner: &Owner) {
        for (player, run) in self.held(owner) {
            // The next playback tries the full size again: the machine may be less busy.
            self.slowed.lock().unwrap().remove(&run.item);
            run.end("stopped");
            self.forget(&player, &run);
        }
    }

    /// Whether a run of the play session is going.
    pub(crate) fn active(&self, session: &str) -> bool {
        !self.held(&Owner { device: None, session: Some(session.to_owned()) }).is_empty()
    }

    /// A ping or a report of `session` keeps its run going.
    pub(crate) fn touch(&self, session: &str) {
        for (_, run) in self.held(&Owner { device: None, session: Some(session.to_owned()) }) {
            *run.touched.lock().unwrap() = Instant::now();
        }
    }
}
