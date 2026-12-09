export type KeyActions = Record<string, () => void>;

export const keyHandler = (actions: () => KeyActions, wake: () => void) => (e: KeyboardEvent) => {
    wake();
    const action = actions()[e.key];
    // Inputs keep their own keys (volume slider), but not Back; Space on a focused button clicks it.
    if (!action || (e.target instanceof HTMLInputElement && e.key !== 'Escape') || (e.key === ' ' && e.target instanceof HTMLButtonElement)) return;
    e.preventDefault();
    action();
};

// The speeds of jellyfin-web's playback menu; the Vitesse menu lists them too.
export const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3, 3.5, 4];

/** The speed one step up (dir 1) or down (dir -1) from `rate`, held at both ends. */
export const neighbourSpeed = (rate: number, dir: 1 | -1) => {
    const ahead = SPEEDS.filter((s) => (dir > 0 ? s > rate : s < rate));
    return dir > 0 ? (ahead[0] ?? SPEEDS[SPEEDS.length - 1]) : (ahead[ahead.length - 1] ?? SPEEDS[0]);
};

/** Digits seek to N × 10 % of the length, Home to the start, End to the end. */
export const ratioKeys = (seekTo: (ratio: number) => void): KeyActions => {
    const keys: KeyActions = { Home: () => seekTo(0), End: () => seekTo(1) };
    for (let n = 0; n <= 9; n++) keys[String(n)] = () => seekTo(n / 10);
    return keys;
};
