import { createSignal } from 'solid-js';
import { System_bitrateTest } from '../api/apis/System';

// Bits per second the browser can take from the server, scaled by 0.7 for the stream's own overhead.
export const [bandwidth, setBandwidth] = createSignal<number | undefined>();

const KEY = 'larafin-bandwidth';
const HOUR = 3600000;
const FALLBACK = 1500000;
// [bytes, bps under which the test stops]: the last probe always ends the test.
const PROBES: [number, number][] = [
    [500000, 500000],
    [1000000, 20000000],
    [3000000, Infinity],
];
// The measure in flight, shared by every caller until it ends.
let pending: Promise<number> | undefined;

const probe = async (size: number): Promise<number> => {
    // Chrome 61 WebViews have no AbortController: the timeout still ends the test, the download runs on unseen.
    const ctl = typeof AbortController === 'function' ? new AbortController() : undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const late = new Promise<never>((_, reject) => {
        timer = setTimeout(() => {
            ctl?.abort();
            reject(new Error('timeout'));
        }, 5000);
    });
    try {
        const started = performance.now();
        await Promise.race([System_bitrateTest({ query: { size }, signal: ctl?.signal }), late]);
        return (size * 8) / ((performance.now() - started) / 1000);
    } finally {
        clearTimeout(timer);
    }
};

const run = async (): Promise<number> => {
    let last: number | undefined;
    try {
        for (const [size, below] of PROBES) {
            last = await probe(size);
            if (last < below) break;
        }
    } catch {
        // A failed or slow probe ends the test with the last good value.
    }
    return last === undefined ? FALLBACK : Math.round(last * 0.7);
};

/** The bandwidth measured within the hour, from localStorage. */
const fresh = (): number | undefined => {
    const cached = JSON.parse(localStorage.getItem(KEY) ?? 'null') as { value: number; at: number } | null;
    return cached && Date.now() - cached.at < HOUR ? cached.value : undefined;
};

/** The bandwidth: the fresh one kept, else a measure (shared with one already running). Resolves, never rejects. */
export function measured(): Promise<number> {
    const value = fresh();
    if (value !== undefined) {
        setBandwidth(value);
        return Promise.resolve(value);
    }
    pending ??= run().then((done) => {
        pending = undefined;
        localStorage.setItem(KEY, JSON.stringify({ value: done, at: Date.now() }));
        setBandwidth(done);
        return done;
    });
    return pending;
}

/** Measures the bandwidth once an hour; a fresh measure is kept in localStorage. */
export function measure(): void {
    void measured();
}
