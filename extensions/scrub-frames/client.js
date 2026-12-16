// Small pictures of the video, before and after the position aimed at on the bar.
// One sheet holds the whole video; the server makes it the first time an item is played, so it asks again until it is there.
const SIDE = 0.6;
const COLUMNS = 10;
const RETRY_MS = 15000;
let conf = { step: 10, count: 2, width: 160 };
// The sheet of the item being played: a promise of { url, w, h, count } (the cell's size), or of null when there is none.
let sheet = { item: null, ready: Promise.resolve(null), timer: 0 };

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
    el.className = `${cls} scrub-frames-loading`;
    el.style.width = `${width}px`;
    el.style.height = `${Math.round((width * 9) / 16)}px`;
    void sheet.ready.then((s) => {
        el.classList.remove('scrub-frames-loading');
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

export default function (host) {
    // The server makes the sheet from the same settings: read before any picture is placed.
    void host.settings().then((s) => {
        const n = (v, d, min, max) => (Number(v) >= min && Number(v) <= max ? Number(v) : d);
        conf = { step: n(s.step, 10, 1, 600), count: n(s.count, 2, 0, 10), width: n(s.width, 160, 32, 640) };
        host.slot('player.preview', (el, ctx) => {
            if (!ctx || !ctx.total) return;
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
    });
}
