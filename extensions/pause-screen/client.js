// Pause screen: after a pause, a dark veil over the picture with the title, its logo and what the viewer needs to resume.
const TICKS = 1e7; // Jellyfin's ticks per second
const DEFAULT = 5; // seconds of pause before the veil, when the user chose none
const MIN = 3;
const MAX = 60;
const KEY = 'larafin-pause-screen'; // device-wide: an extension gets no user id to key it by

let app = null; // the host, given to the default export
let t = () => '';

const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});

// The seconds of pause before the veil, 0 when it is off.
function delayOf(stored) {
    if (stored === 'off') return 0;
    const n = Number(stored);
    return n >= MIN && n <= MAX ? n : DEFAULT;
}

function titles(item) {
    if (item.Type !== 'Episode' || !item.SeriesName) return { title: item.Name, sub: '' };
    const code = item.ParentIndexNumber != null && item.IndexNumber != null ? `S${item.ParentIndexNumber}:E${item.IndexNumber} · ` : '';
    return { title: item.SeriesName, sub: code + item.Name };
}

// An episode shows its series' logo; a missing one falls back to the item's own.
function logoOf(item) {
    const parent = item.ParentLogoItemId && item.ParentLogoImageTag ? { id: item.ParentLogoItemId, tag: item.ParentLogoImageTag } : null;
    const own = item.ImageTags && item.ImageTags.Logo ? { id: item.Id, tag: item.ImageTags.Logo } : null;
    return (item.Type === 'Episode' && parent) || own;
}

// The clock time the video ends if it plays on from now, `seconds` left.
function endsAt(seconds, now) {
    return new Date(now + seconds * 1000).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
}

function runtimeText(seconds) {
    const m = Math.round(seconds / 60);
    return m >= 60 ? t('hm', { h: Math.floor(m / 60), m: m % 60 }) : t('min', { m });
}

// Pauses longer than the delay raise the veil; a movement, a key or the end of the pause take it away.
function overlay(el, ctx) {
    const video = ctx && ctx.video ? ctx.video() : null;
    if (!video) return undefined;
    const item = ctx.item;
    const veil = tag('div', '', 'pause-screen');
    veil.hidden = true;
    el.append(veil);
    let timer = 0;
    let gone = false;
    let info = null; // the full item, fetched at the first veil

    const hide = () => {
        clearTimeout(timer);
        veil.hidden = true;
    };
    // An episode has no genres of its own: like Jellyfin, it shows its series'. Fetched only when missing.
    const seriesGenres = (full) => {
        const it = Object.assign({}, item, full);
        if (it.Type !== 'Episode' || (it.Genres && it.Genres.length > 0) || !it.SeriesId) return full;
        return app.api(`/Items/${it.SeriesId}`).then((r) => (r.ok ? r.json() : {})).catch(() => ({})).then((s) => Object.assign({}, full, { Genres: s.Genres || [] }));
    };
    const load = () => (info = info || app.api(`/Items/${item.Id}`).then((r) => (r.ok ? r.json() : {})).catch(() => ({})).then(seriesGenres));

    function fill(it) {
        const { title, sub } = titles(it);
        const logo = logoOf(it);
        const head = logo ? tag('img', '', 'pause-screen-logo') : tag('h1', title);
        if (logo) {
            head.src = app.url(`/Items/${logo.id}/Images/Logo?maxWidth=500&tag=${logo.tag}`);
            head.alt = title;
            head.onerror = () => head.replaceWith(tag('h1', title));
        }
        const total = video.duration > 0 && isFinite(video.duration) ? video.duration : (it.RunTimeTicks || 0) / TICKS;
        const left = Math.max(0, total - video.currentTime);
        const meta = [it.ProductionYear, total ? runtimeText(total) : '', left ? t('ends', { time: endsAt(left, Date.now()) }) : ''].filter(Boolean).join(' · ');
        const rating = it.CommunityRating > 0 && tag('p', `★ ${it.CommunityRating.toFixed(1)}`, 'pause-screen-meta');
        const genres = Array.isArray(it.Genres) && it.Genres.length > 0 && tag('p', it.Genres.join(', '), 'pause-screen-meta');
        veil.textContent = '';
        // Falsy parts are dropped: a 0 or an undefined would otherwise print as text.
        veil.append(...[head, sub && tag('h2', sub), meta && tag('p', meta, 'pause-screen-meta'), rating, genres, it.Overview && tag('p', it.Overview, 'pause-screen-overview')].filter(Boolean));
    }

    function show() {
        load().then((full) => {
            if (gone || !video.paused || video.ended) return;
            fill(Object.assign({}, item, full));
            veil.hidden = false;
        });
    }

    function onPause() {
        clearTimeout(timer);
        const delay = delayOf(localStorage.getItem(KEY));
        if (delay && !video.ended) timer = setTimeout(show, delay * 1000);
    }

    const events = [['pause', onPause], ['play', hide], ['playing', hide], ['seeking', hide], ['ended', hide]];
    events.forEach(([name, fn]) => video.addEventListener(name, fn));
    window.addEventListener('keydown', hide);
    window.addEventListener('pointermove', hide);
    return () => {
        gone = true;
        hide();
        events.forEach(([name, fn]) => video.removeEventListener(name, fn));
        window.removeEventListener('keydown', hide);
        window.removeEventListener('pointermove', hide);
        veil.remove();
    };
}

function settings(el) {
    const stored = localStorage.getItem(KEY);
    const on = Object.assign(tag('input', '', 'focusable'), { type: 'checkbox', checked: stored !== 'off' });
    const seconds = Object.assign(tag('input', '', 'focusable'), { type: 'number', min: MIN, max: MAX, value: delayOf(stored) });
    seconds.disabled = !on.checked;
    const save = () => localStorage.setItem(KEY, on.checked ? String(delayOf(seconds.value)) : 'off');
    const check = (input, name) => {
        input.dataset.nav = '';
        const label = tag('label', '', 'check');
        label.append(input, name);
        return label;
    };
    const field = (input, name) => {
        input.dataset.nav = '';
        const label = tag('label', name, 'form-field');
        label.append(input);
        return label;
    };
    on.addEventListener('change', () => {
        seconds.disabled = !on.checked;
        save();
    });
    seconds.addEventListener('change', save);
    const box = tag('section', '', 'form-grid pause-screen-prefs');
    box.append(check(on, t('on')), field(seconds, t('delay')));
    el.append(box);
    return () => box.remove();
}

export default function (host) {
    app = host;
    t = host.t;
    host.slot('settings.links', (el) => {
        const link = Object.assign(tag('a', '', 'menu-item'), { href: '/web/extensions/pause-screen/' });
        link.dataset.nav = '';
        const icon = tag('span', 'pause_presentation', 'material-icons mr-4 text-muted');
        icon.setAttribute('aria-hidden', 'true');
        link.append(icon, t('title'));
        el.append(link);
        return () => link.remove();
    });
    host.page((view) => {
        const el = tag('div', '', 'mx-auto max-w-6xl px-4 py-6');
        view.append(el);
        el.append(tag('h1', t('title'), 'section-title'));
        return settings(el);
    });
    host.slot('player.overlay', overlay);
}
