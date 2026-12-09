// On TV, Chromium's lazy loading starts every image within a screen or two at once, and their parallel decoding stalls the remote.
// Here at most SLOTS images load and decode at a time, the nearest to the screen first; the rest wait until a scroll brings them close.
const SLOTS = 1;
// While the remote moves, nothing new decodes: the TV's two cores go to the motion, the pictures follow when it stops.
const QUIET_MS = 400;
let lastKey = -QUIET_MS;
addEventListener('keydown', () => (lastKey = performance.now()), true);
const waiting: { el: HTMLImageElement; src: string; done: () => void }[] = [];
let running = 0;

// A waiting image is hidden (no src): its frame, the parent, stands in for it.
const box = (el: Element) => el.parentElement ?? el;
// Where each waiting image stands, as an observer reports it: reading it here would force a layout of the whole page on every pass.
const spots = new Map<Element, DOMRectReadOnly | null>();
const seen = (entries: IntersectionObserverEntry[]) => {
    for (const e of entries) spots.set(e.target, e.isIntersecting ? e.boundingClientRect : null);
    later();
};
const watch = new IntersectionObserver(seen, { rootMargin: '50%' });
// A row's scroll box clips its cards: the page's observer never sees the card past its edge, whatever its margin, and each step right met a grey card.
// So a row watches its own cards a row's width ahead and behind, and the page watches the row.
const rows = new WeakMap<Element, IntersectionObserver>();
const rowOf = (el: Element) => box(el).parentElement?.closest('.scroller') ?? null;
const observerOf = (el: Element) => {
    const row = rowOf(el);
    if (!row) return watch;
    let o = rows.get(row);
    if (!o) rows.set(row, (o = new IntersectionObserver(seen, { root: row, rootMargin: '0px 100%' }))), watch.observe(row);
    return o;
};
// shortcut: the rect is the one seen when the image came near, not where it stands now; refresh it on scroll if the order matters.
const distance = (el: Element) => {
    const row = rowOf(el);
    const r = spots.get(box(el));
    return r && (!row || spots.get(row)) ? Math.abs(r.top + r.height / 2 - innerHeight / 2) + Math.abs(r.left + r.width / 2 - innerWidth / 2) / 2 : Infinity;
};

function pump() {
    const wait = lastKey + QUIET_MS - performance.now();
    if (wait > 0) return void setTimeout(later, wait);
    for (let i = waiting.length - 1; i >= 0; i--) if (!waiting[i].el.isConnected) forget(waiting.splice(i, 1)[0].el);
    for (const k of spots.keys()) if (!k.isConnected) watch.unobserve(k), spots.delete(k);
    while (running < SLOTS) {
        let best = -1;
        let score = Infinity;
        waiting.forEach((w, i) => {
            const d = distance(w.el);
            if (d < score) [best, score] = [i, d];
        });
        if (best < 0) return;
        if (!running) prefetch(best);
        const [w] = waiting.splice(best, 1);
        forget(w.el);
        running++;
        w.el.src = fit(w.el, w.src);
        // A broken image rejects decode(): its own onError still fires and shows the fallback.
        // A decode that never settles must not hold its slot: after 4 s the image shows as it is.
        // Chrome before 64 has no decode(): the load stands for it.
        const decoded = w.el.decode ? w.el.decode() : new Promise((ok, no) => (w.el.addEventListener('load', ok), w.el.addEventListener('error', no)));
        void Promise.race([decoded, new Promise((ok) => setTimeout(ok, 4000))])
            .then(w.done, () => {})
            .finally(() => {
                running--;
                pump();
            });
    }
}

/** The TV holds every decoded picture in its 2 GB: ask for the pixels the frame shows, not the larger default, at a lighter quality. */
function fit(el: HTMLImageElement, src: string) {
    // The frame's width: the image itself has no box until its src is set.
    const px = Math.ceil((box(el).clientWidth * devicePixelRatio) / 50) * 50;
    return px > 0 ? src.replace(/fillWidth=\d+/, `fillWidth=${px}`).replace(/quality=\d+/, 'quality=80') : src;
}

const forget = (el: Element) => (observerOf(el).unobserve(box(el)), spots.delete(box(el)));

// While one picture decodes, the next few near ones download in one go: their bytes wait in the cache, not decoded, until their turn.
const BATCH = 6;
const fetched = new Set<string>();
function prefetch(skip: number) {
    waiting
        .filter((w, i) => i !== skip && distance(w.el) < Infinity)
        .sort((a, b) => distance(a.el) - distance(b.el))
        .slice(0, BATCH)
        .map((w) => fit(w.el, w.src))
        .forEach((url) => !fetched.has(url) && (fetched.add(url), (new Image().src = url)));
}

let scheduled = 0;
const later = () => (scheduled ||= window.setTimeout(() => ((scheduled = 0), pump()), 100));

/** Gives `el` its `src` once its turn comes, then calls `done` when it is decoded and can show without a stall. */
export function queueDecode(el: HTMLImageElement, src: string, done: () => void) {
    waiting.push({ el, src, done });
    observerOf(el).observe(box(el));
    later();
}
