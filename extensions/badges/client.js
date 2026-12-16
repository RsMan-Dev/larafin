// Each family is its own module, imported only once its setting is on.
const FAMILIES = [
    ['quality', () => import('./quality.js')],
    ['languages', () => import('./languages.js')],
    ['genres', () => import('./genres.js')],
    ['ratings', () => import('./ratings.js')],
    ['age', () => import('./age.js')],
    ['people', () => import('./people.js')],
    ['logos', () => import('./logos.js')],
    ['custom', () => import('./custom.js')],
    ['status', () => import('./status.js')],
    ['playback', () => import('./playback.js')],
];
const CORNERS = ['tl', 'tr', 'bl', 'br'];

// The cards built within 200 ms are asked for in one request: a TV builds a card per frame, and one request per
// card cost about 16 ms each on a TV-paced bench while its row filled.
const cache = new Map();
const episodes = new Map();
let waiting = new Map();
let config = null;

function ask(id) {
    if (cache.has(id)) return cache.get(id);
    const promise = new Promise((resolve) => {
        if (waiting.size === 0) setTimeout(flush, 200);
        waiting.set(id, resolve);
    });
    cache.set(id, promise);
    return promise;
}

async function flush() {
    const batch = waiting;
    waiting = new Map();
    let items = [];
    try {
        const { host, fields } = await config;
        const r = await host.api(`/Items?Ids=${[...batch.keys()].join(',')}&Fields=${fields}&EnableImages=false`);
        if (r.ok) items = (await r.json()).Items || [];
    } catch (error) {
        console.error('badges', error);
    }
    const byId = new Map(items.map((i) => [i.Id, i]));
    for (const [id, resolve] of batch) resolve(byId.get(id) || null);
}

// A Series or Season card shows the first episode's data in the families that set `episode`. The cards built within 200 ms
// share one request for their S01E01; a series or season without one asks for its own first episode.
let firstWaiting = new Map();
function firstEpisode(c, id) {
    if (!episodes.has(id)) {
        episodes.set(id, new Promise((resolve) => {
            if (firstWaiting.size === 0) setTimeout(flushFirst, 200, c);
            firstWaiting.set(id, resolve);
        }));
    }
    return episodes.get(id);
}

async function flushFirst(c) {
    const batch = firstWaiting;
    firstWaiting = new Map();
    let items = null;
    try {
        const r = await c.host.api(`/Items?AncestorIds=${[...batch.keys()].join(',')}&IncludeItemTypes=Episode&ParentIndexNumber=1&IndexNumber=1&Recursive=true&Fields=${c.fields}&EnableImages=false`);
        if (r.ok) items = (await r.json()).Items || [];
    } catch (error) {
        console.error('badges', error);
    }
    for (const [id, resolve] of batch) {
        const found = items && items.find((e) => e.SeriesId === id || e.ParentId === id);
        resolve(items && !found ? ownFirst(c, id) : found || null);
    }
}

function ownFirst(c, id) {
    return c.host.api(`/Items?ParentId=${id}&Recursive=true&IncludeItemTypes=Episode&SortBy=ParentIndexNumber,IndexNumber&Limit=1&Fields=${c.fields}&EnableImages=false`)
        .then((r) => (r.ok ? r.json() : { Items: [] }))
        .then((body) => (body.Items || [])[0] || null);
}

// A family that fails is logged; the others still draw on the card.
function run(f, c, item, series) {
    const subject = f.episode && series ? firstEpisode(c, item.Id) : item;
    return Promise.resolve(subject)
        .then((s) => (s ? f.chips(s, c.settings, { host: c.host, series }) : []))
        .then((nodes) => nodes || [])
        .catch((error) => {
            console.error(`badges ${f.key}`, error);
            return [];
        });
}

function cornerOf(settings, f) {
    const picked = settings[`${f.key}_corner`];
    return CORNERS.includes(picked) ? picked : f.corner;
}

function corner(el, settings, f) {
    const name = cornerOf(settings, f);
    let box = el.querySelector(`.badges-${name}`);
    if (!box) {
        box = Object.assign(document.createElement('div'), { className: `badges-corner badges-${name}` });
        el.append(box);
    }
    return box;
}

export default function (host) {
    config = host.settings().then((settings) => Promise.all(FAMILIES.filter(([key]) => settings[key]).map(([, load]) => load().then((m) => m.default))).then((families) => {
        // Badges in the top right corner: style.css moves the card's played mark onto the card's corner.
        document.documentElement.classList.toggle('badges-tr', families.some((f) => cornerOf(settings, f) === 'tr'));
        const fields = [...new Set([].concat(...families.map((f) => f.fields)))].join(',');
        return { host, settings, families, fields };
    }));
    host.slot('card.badges', (el, item) => {
        if (!item || !item.Id) return;
        let gone = false;
        config.then((c) => {
            const applying = c.families.filter((f) => f.types.includes(item.Type));
            if (!applying.length) return;
            return ask(item.Id).then((full) => {
                if (gone || !full) return;
                const series = ['Series', 'Season'].includes(full.Type) ? full : null;
                return Promise.all(applying.map((f) => run(f, c, full, series))).then((lists) => {
                    if (gone) return;
                    el.textContent = '';
                    applying.forEach((f, i) => {
                        if (lists[i].length) corner(el, c.settings, f).append(...lists[i]);
                    });
                });
            });
        }).catch((error) => console.error('badges', error));
        return () => {
            gone = true;
            el.textContent = '';
        };
    });
}
