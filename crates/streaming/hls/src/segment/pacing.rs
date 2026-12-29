/// The seconds a run may stay ahead of the segment asked before it pauses, by default: the floor of the player's reserve's
/// tenth, `AHEAD_FLOOR`, or `AHEAD_SEGMENTS` segments when those are longer.
const AHEAD_FLOOR: f64 = 12.0;

const AHEAD_SEGMENTS: f64 = 4.0;

pub(crate) fn ahead_delay(length: f64) -> f64 {
    (AHEAD_SEGMENTS * length).max(AHEAD_FLOOR)
}

/// The speed a run is read at once it has its lead (`burst`), as a share of real time: enough to keep ahead of the player
/// without taking every core.
pub(crate) const READ_RATE: f64 = 1.5;

/// The seconds of film a run makes at full speed for a player not seen full yet (`Links::fills_to`): one that holds more is
/// filled a little slower, at `READ_RATE`.
const FIRST_FILL: f64 = 50.0;

/// The seconds of film a new run reads at full speed: its lead over the player, plus what the player's reserve lacks (all of
/// it at a start or after a seek).
pub(crate) fn burst(length: f64, reserve: Option<f64>, fills_to: Option<f64>) -> f64 {
    ahead_delay(length) + (fills_to.unwrap_or(FIRST_FILL) - reserve.unwrap_or(0.0)).max(0.0)
}

/// `args` reading the file at `READ_RATE` after `burst` seconds: input options, so before the first input's own.
pub(crate) fn paced(mut args: Vec<std::ffi::OsString>, burst: f64) -> Vec<std::ffi::OsString> {
    if let Some(at) = args.iter().position(|a| a == "-ss").or_else(|| args.iter().position(|a| a == "-i")) {
        let options = ["-readrate".to_owned(), READ_RATE.to_string(), "-readrate_initial_burst".to_owned(), format!("{burst:.1}")];
        args.splice(at..at, options.map(Into::into));
    }
    args
}
