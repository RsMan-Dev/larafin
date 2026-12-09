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
const watch = new IntersectionObserver(
    (entries) => {
        for (const e of entries) spots.set(e.target, e.isIntersecting ? e.boundingClientRect : null);
        later();
    },
    { rootMargin: '50%' },
);
// shortcut: the rect is the one seen when the image came near, not where it stands now; refresh it on scroll if the order matters.
const distance = (el: Element) => {
    const r = spots.get(box(el));
    return r ? Math.abs(r.top + r.height / 2 - innerHeight / 2) + Math.abs(r.left + r.width / 2 - innerWidth / 2) / 2 : Infinity;
};

function pump() {
    const wait = lastKey + QUIET_MS - performance.now();
    if (wait > 0) return void setTimeout(later, wait);
    for (let i = waiting.length - 1; i >= 0; i--) if (!waiting[i].el.isConnected) forget(waiting.splice(i, 1)[0].el);
    while (running < SLOTS) {
        let best = -1;
        let score = Infinity;
        waiting.forEach((w, i) => {
            const d = distance(w.el);
            if (d < score) [best, score] = [i, d];
        });
        if (best < 0) return;
        const [w] = waiting.splice(best, 1);
        forget(w.el);
        running++;
        w.el.src = fit(w.el, w.src);
        // A broken image rejects decode(): its own onError still fires and shows the fallback.
        // A decode that never settles must not hold its slot: after 4 s the image shows as it is.
        void Promise.race([w.el.decode(), new Promise((ok) => setTimeout(ok, 4000))])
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

const forget = (el: Element) => (watch.unobserve(box(el)), spots.delete(box(el)));

let scheduled = 0;
const later = () => (scheduled ||= window.setTimeout(() => ((scheduled = 0), pump()), 100));

/** Gives `el` its `src` once its turn comes, then calls `done` when it is decoded and can show without a stall. */
export function queueDecode(el: HTMLImageElement, src: string, done: () => void) {
    waiting.push({ el, src, done });
    watch.observe(box(el));
    later();
}
