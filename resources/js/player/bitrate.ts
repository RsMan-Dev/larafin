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
let running = false;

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

/** Measures the bandwidth once an hour; a fresh measure is kept in localStorage. */
export function measure(): void {
    const cached = JSON.parse(localStorage.getItem(KEY) ?? 'null') as { value: number; at: number } | null;
    if (cached && Date.now() - cached.at < HOUR) {
        setBandwidth(cached.value);
        return;
    }
    if (running) return;
    running = true;
    void run().then((value) => {
        running = false;
        localStorage.setItem(KEY, JSON.stringify({ value, at: Date.now() }));
        setBandwidth(value);
    });
}
