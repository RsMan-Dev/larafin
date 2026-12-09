// Small pictures of the video: before and after the position the arrows aim at, and a strip of the whole video under the controls.
// One sheet holds the whole video; the server makes it the first time an item is played, so it asks again until it is there.
const SIDE = 0.6;
const COLUMNS = 10;
const STRIP_CELL = 96;
const RETRY_MS = 15000;
let conf = { step: 10, count: 2, width: 160 };
// The sheet of the item being played: a promise of { url, w, h, count } (the cell's size), or of null when there is none.
let sheet = { item: null, ready: Promise.resolve(null), timer: 0 };
// The strip under the controls, built once per item and width: the context changes every second while playing.
let strip = { key: '', ready: null, node: null, cells: [], span: 0, seconds: 0 };

function load(host, item) {
    if (sheet.item === item) return;
    // Its picture freed once the next one replaces it, even if it arrives after.
    void sheet.ready.then((s) => s && URL.revokeObjectURL(s.url));
    clearTimeout(sheet.timer);
    let done;
    const current = (sheet = { item, ready: new Promise((r) => (done = r)), timer: 0 });
    const again = () => {
        if (sheet !== current) return done(null);
        // Only while the player is on screen; leaving it lets the next visit ask anew.
        if (document.querySelector('[data-extension="scrub-frames"]')) current.timer = setTimeout(ask, RETRY_MS);
        else {
            current.item = null;
            done(null);
        }
    };
    const ask = () =>
        host
            .fetch(`/sheet?item=${item}`)
            .then((r) => {
                if (r.status === 202) return again();
                if (!r.ok) return done(null);
                const count = Number(r.headers.get('X-Count')) || 1;
                return r.blob().then((b) => {
                    const img = new Image();
                    // Not img.decode(): Chrome 61's WebView lacks it.
                    img.onload = () => done({ url: img.src, count, w: img.naturalWidth / COLUMNS, h: img.naturalHeight / Math.ceil(count / COLUMNS) });
                    img.onerror = () => done(null);
                    img.src = URL.createObjectURL(b);
                });
            })
            .catch(again);
    ask();
}

function box(seconds, width, cls) {
    const el = document.createElement('div');
    el.className = cls;
    el.style.width = `${width}px`;
    el.style.height = `${Math.round((width * 9) / 16)}px`;
    void sheet.ready.then((s) => {
        if (!s) return;
        const k = Math.min(s.count - 1, Math.floor(seconds / conf.step));
        const scale = width / s.w;
        el.style.height = `${Math.round(s.h * scale)}px`;
        el.style.backgroundImage = `url(${s.url})`;
        el.style.backgroundSize = `${COLUMNS * width}px auto`;
        el.style.backgroundPosition = `-${(k % COLUMNS) * width}px -${Math.floor(k / COLUMNS) * s.h * scale}px`;
    });
    return el;
}

function mark(s) {
    const here = Math.floor(s.seconds / s.span);
    s.cells.forEach((c, i) => c.classList.toggle('scrub-frames-here', i === here));
}

function timeline(el, ctx, item) {
    const width = el.clientWidth;
    if (!width) return;
    const key = `${item}:${ctx.total}:${width}`;
    if (strip.key !== key || strip.ready !== sheet.ready) {
        const current = (strip = { key, ready: sheet.ready, node: document.createElement('div'), cells: [], span: 0, seconds: 0 });
        current.node.className = 'scrub-frames-strip';
        // Filled once the sheet is there: an empty strip takes no room under the controls.
        void sheet.ready.then((s) => {
            if (!s || strip !== current) return;
            const count = Math.max(1, Math.floor(width / (STRIP_CELL + 4)));
            const cell = (width - 4 * (count - 1)) / count;
            current.span = ctx.total / count;
            for (let i = 0; i < count; i++) current.cells.push(current.node.appendChild(box((i + 0.5) * current.span, cell, 'scrub-frames-box')));
            mark(current);
        });
    }
    strip.seconds = ctx.seconds;
    mark(strip);
    el.append(strip.node);
}

export default function (host) {
    // The server makes the sheet from the same settings: read before any picture is placed.
    void host.settings().then((s) => {
        const n = (v, d, min, max) => (Number(v) >= min && Number(v) <= max ? Number(v) : d);
        conf = { step: n(s.step, 10, 1, 600), count: n(s.count, 2, 0, 10), width: n(s.width, 160, 32, 640) };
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
            const item = ctx.itemId.replace(/-/g, '');
            load(host, item);
            timeline(el, ctx, item);
        });
    });
}
