// Small pictures of the video: before and after the position the arrows aim at, and a strip of the whole video under the controls.
// One sheet holds the whole video; the server makes it the first time an item is played, so it asks again until it is there.
const SIDE = 0.6;
const COLUMNS = 10;
const STRIP_CELL = 96;
const RETRY_MS = 15000;
let conf = { step: 10, count: 2, width: 160 };
// The sheet of the item being played: a promise of { url, w, h, count } (the cell's size), null while it is being made.
let sheet = { item: null, ready: null, timer: 0 };

function load(host, item) {
    if (sheet.item === item) return;
    if (sheet.ready) sheet.ready.then((s) => s && URL.revokeObjectURL(s.url));
    clearTimeout(sheet.timer);
    sheet = { item, ready: null, timer: 0 };
    const ask = () =>
        host
            .fetch(`/sheet?item=${item}&step=${conf.step}&w=${conf.width}`)
            .then((r) => {
                if (sheet.item !== item) return;
                if (r.status === 202) sheet.timer = setTimeout(ask, RETRY_MS);
                if (!r.ok || r.status === 202) return;
                const count = Number(r.headers.get('X-Count')) || 1;
                return r.blob().then((b) => {
                    const img = new Image();
                    img.src = URL.createObjectURL(b);
                    sheet.ready = img.decode().then(() => ({ url: img.src, count, w: img.naturalWidth / COLUMNS, h: img.naturalHeight / Math.ceil(count / COLUMNS) }));
                });
            })
            .catch(() => {});
    ask();
}

function box(seconds, width, cls) {
    const el = document.createElement('div');
    el.className = cls;
    el.style.width = `${width}px`;
    el.style.height = `${Math.round((width * 9) / 16)}px`;
    if (sheet.ready)
        sheet.ready.then((s) => {
            const k = Math.min(s.count - 1, Math.floor(seconds / conf.step));
            const scale = width / s.w;
            el.style.height = `${Math.round(s.h * scale)}px`;
            el.style.backgroundImage = `url(${s.url})`;
            el.style.backgroundSize = `${COLUMNS * width}px auto`;
            el.style.backgroundPosition = `-${(k % COLUMNS) * width}px -${Math.floor(k / COLUMNS) * s.h * scale}px`;
        });
    return el;
}

export default function (host) {
    host.settings().then((s) => {
        const n = (v, d, min) => (Number(v) >= min ? Number(v) : d);
        conf = { step: n(s.step, 10, 1), count: n(s.count, 2, 0), width: n(s.width, 160, 32) };
    });
    host.slot('player.preview', (el, ctx) => {
        // A pointer shows the bar's own frame where it stands: the pictures only follow the arrows.
        if (!ctx || !ctx.keys || !ctx.total) return;
        load(host, ctx.itemId.replace(/-/g, ''));
        const at = Math.round(ctx.seconds / conf.step) * conf.step;
        // Without the server's trickplay, the picture of the position itself comes from here too.
        if (!ctx.trick) el.append(box(at, conf.width, 'scrub-frames-box'));
        for (const side of [-1, 1]) {
            const row = document.createElement('div');
            row.className = `scrub-frames-row ${side < 0 ? 'scrub-frames-before' : 'scrub-frames-after'}`;
            for (let k = 1; k <= conf.count; k++) {
                const t = at + side * k * conf.step;
                if (t < 0 || t > ctx.total) continue;
                const cell = box(t, conf.width * SIDE, 'scrub-frames-box scrub-frames-side');
                if (side < 0) row.prepend(cell);
                else row.append(cell);
            }
            el.append(row);
        }
    });
    host.slot('player.timeline', (el, ctx) => {
        if (!ctx || !ctx.total) return;
        load(host, ctx.itemId.replace(/-/g, ''));
        // Nothing to show until the sheet is there: an empty strip would only push the controls.
        if (!sheet.ready) return;
        const strip = document.createElement('div');
        strip.className = 'scrub-frames-strip';
        el.append(strip);
        const count = Math.max(1, Math.floor(strip.clientWidth / (STRIP_CELL + 4)));
        const width = (strip.clientWidth - 4 * (count - 1)) / count;
        const span = ctx.total / count;
        for (let i = 0; i < count; i++) {
            const cell = box((i + 0.5) * span, width, 'scrub-frames-box');
            if (ctx.seconds >= i * span && ctx.seconds < (i + 1) * span) cell.className += ' scrub-frames-here';
            strip.append(cell);
        }
    });
}
