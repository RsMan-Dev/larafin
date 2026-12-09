// Pictures before and after the position the arrows aim at, as a streaming app's scrubbing shows where each press lands.
// Each comes from this extension's route, made on demand: no picture is stored on the server.
const SIDE = 0.6;
const KEEP = 80;
let conf = { step: 10, count: 2, width: 192 };
// Object URLs of the pictures already fetched, oldest first: a press redraws the row without asking again.
const urls = new Map();

function picture(host, item, seconds) {
    const key = `${item}:${seconds}`;
    let url = urls.get(key);
    if (!url) {
        url = host
            .fetch(`/frame?item=${item}&t=${seconds}&w=${conf.width}`)
            .then((r) => (r.ok ? r.blob() : null))
            .then((b) => b && URL.createObjectURL(b))
            .catch(() => null);
        urls.set(key, url);
        if (urls.size > KEEP) {
            const [oldest, gone] = urls.entries().next().value;
            urls.delete(oldest);
            gone.then((u) => u && URL.revokeObjectURL(u));
        }
    }
    return url;
}

function box(host, item, seconds, scale) {
    const el = document.createElement('div');
    el.className = scale < 1 ? 'scrub-frames-box scrub-frames-side' : 'scrub-frames-box';
    el.style.width = `${conf.width * scale}px`;
    el.style.height = `${Math.round((conf.width * scale * 9) / 16)}px`;
    picture(host, item, seconds).then((url) => {
        if (url) el.style.backgroundImage = `url(${url})`;
    });
    return el;
}

export default function (host) {
    host.settings().then((s) => {
        const n = (v, d, min) => (Number(v) >= min ? Number(v) : d);
        conf = { step: n(s.step, 10, 1), count: n(s.count, 2, 0), width: n(s.width, 192, 32) };
    });
    host.slot('player.preview', (el, ctx) => {
        // A pointer shows the bar's own frame where it stands: the pictures only follow the arrows.
        if (!ctx || !ctx.keys) return;
        const item = ctx.itemId.replace(/-/g, '');
        // On the step's grid, so each picture serves again once the position moves past it.
        const at = Math.round(ctx.seconds / conf.step) * conf.step;
        // Without the server's trickplay, the picture of the position itself comes from here too.
        if (!ctx.trick) el.append(box(host, item, at, 1));
        for (const side of [-1, 1]) {
            const row = document.createElement('div');
            row.className = `scrub-frames-row ${side < 0 ? 'scrub-frames-before' : 'scrub-frames-after'}`;
            for (let k = 1; k <= conf.count; k++) {
                const t = at + side * k * conf.step;
                if (t < 0 || t > ctx.total) continue;
                if (side < 0) row.prepend(box(host, item, t, SIDE));
                else row.append(box(host, item, t, SIDE));
            }
            el.append(row);
        }
    });
}
