// On TV, Chromium's lazy loading starts every image within a screen or two at once, and their parallel decoding stalls the remote.
// Here at most SLOTS images load and decode at a time, the nearest to the screen first; the rest wait for a scroll to bring them close.
const SLOTS = 2;
const waiting: { el: HTMLImageElement; src: string; done: () => void }[] = [];
let running = 0;

const near = (el: Element) => {
    const r = el.getBoundingClientRect();
    return r.bottom > -innerHeight / 2 && r.top < innerHeight * 1.5 && r.right > -innerWidth / 2 && r.left < innerWidth * 1.5;
};
const distance = (el: Element) => {
    const r = el.getBoundingClientRect();
    return Math.abs(r.top + r.height / 2 - innerHeight / 2) + Math.abs(r.left + r.width / 2 - innerWidth / 2) / 2;
};

function pump() {
    for (let i = waiting.length - 1; i >= 0; i--) if (!waiting[i].el.isConnected) waiting.splice(i, 1);
    while (running < SLOTS) {
        let best = -1;
        let score = Infinity;
        waiting.forEach((w, i) => {
            const d = near(w.el) ? distance(w.el) : Infinity;
            if (d < score) [best, score] = [i, d];
        });
        if (best < 0) return;
        const [w] = waiting.splice(best, 1);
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
    const px = Math.ceil((el.clientWidth * devicePixelRatio) / 50) * 50;
    return px > 0 ? src.replace(/fillWidth=\d+/, `fillWidth=${px}`).replace(/quality=\d+/, 'quality=80') : src;
}

let scheduled = 0;
const later = () => (scheduled ||= window.setTimeout(() => ((scheduled = 0), pump()), 100));
document.addEventListener('scroll', later, { capture: true, passive: true });

/** Gives `el` its `src` once its turn comes, then calls `done` when it is decoded and can show without a stall. */
export function queueDecode(el: HTMLImageElement, src: string, done: () => void) {
    waiting.push({ el, src, done });
    later();
}
