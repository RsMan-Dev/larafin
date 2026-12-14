import quality from './quality.js';
import status from './status.js';
import playback from './playback.js';
import languages from './languages.js';
import genres from './genres.js';
import ratings from './ratings.js';
import age from './age.js';
import people from './people.js';
import logos from './logos.js';
import custom from './custom.js';

const FAMILIES = [quality, languages, genres, ratings, age, people, logos, custom, status, playback];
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

// A Series or Season card shows the first episode's data in the families that set `episode`.
function firstEpisode(c, id) {
    if (!episodes.has(id)) {
        episodes.set(id, c.host.api(`/Items?ParentId=${id}&Recursive=true&IncludeItemTypes=Episode&SortBy=ParentIndexNumber,IndexNumber&Limit=1&Fields=${c.fields}&EnableImages=false`)
            .then((r) => (r.ok ? r.json() : { Items: [] }))
            .then((body) => (body.Items || [])[0] || null));
    }
    return episodes.get(id);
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
    config = host.settings().then((settings) => {
        const families = FAMILIES.filter((f) => settings[f.key]);
        // Badges in the top right corner: style.css moves the card's played mark onto the card's corner.
        document.documentElement.classList.toggle('badges-tr', families.some((f) => cornerOf(settings, f) === 'tr'));
        const fields = [...new Set([].concat(...families.map((f) => f.fields)))].join(',');
        return { host, settings, families, fields };
    });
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
