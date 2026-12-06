/** Range and slider step of the subtitle offset, in seconds (as jellyfin-web's subtitle sync). */
export const OFFSET_STEP = 0.1;
export const OFFSET_MAX = 30;

/** Clamps an offset to the range, rounded to the step so repeated steps do not drift. */
export const offsetAt = (v: number) => Math.min(OFFSET_MAX, Math.max(-OFFSET_MAX, Math.round(v * 10) / 10));

/** Moves every cue of a text track by the change from `from` to `to` seconds. */
export function shiftCues(track: TextTrack, from: number, to: number) {
    const d = to - from;
    if (!d || !track.cues) return;
    for (const cue of Array.from(track.cues)) {
        cue.startTime += d;
        cue.endTime += d;
    }
    // Cues already on screen keep their old times until the track's mode is toggled.
    const mode = track.mode;
    track.mode = 'hidden';
    track.mode = mode;
}
