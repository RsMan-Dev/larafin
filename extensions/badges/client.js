// Badges from each item's streams: the cards built within 200 ms are asked for in one request. A TV builds a card per frame:
// gathered per microtask, every card cost a request of its own, about 16 ms each on a TV-paced bench while its row filled.
const cache = new Map();
let waiting = new Map();

function badges(item) {
    const source = (item.MediaSources || [])[0];
    const streams = item.MediaStreams || (source && source.MediaStreams) || [];
    const video = streams.find((s) => s.Type === 'Video') || {};
    const audio = streams.filter((s) => s.Type === 'Audio');
    const found = [];
    if ((video.Width || 0) >= 3800 || (video.Height || 0) >= 2100) found.push('4K');
    const range = `${video.VideoRangeType || ''} ${video.VideoRange || ''}`;
    if (/DOVI/i.test(range)) found.push('DV');
    else if (/HDR10Plus/i.test(range)) found.push('HDR10+');
    else if (/HDR|HLG/i.test(range)) found.push('HDR');
    if (audio.some((a) => /atmos/i.test(`${a.Profile || ''} ${a.Title || ''} ${a.DisplayTitle || ''}`))) found.push('Atmos');
    return found;
}

function ask(host, id) {
    if (cache.has(id)) return cache.get(id);
    const promise = new Promise((resolve) => {
        if (waiting.size === 0) setTimeout(() => flush(host), 200);
        waiting.set(id, resolve);
    });
    cache.set(id, promise);
    return promise;
}

async function flush(host) {
    const batch = waiting;
    waiting = new Map();
    const ids = [...batch.keys()];
    let items = [];
    try {
        const r = await host.api(`/Items?Ids=${ids.join(',')}&Fields=MediaStreams,MediaSources&EnableImages=false`);
        if (r.ok) items = (await r.json()).Items || [];
    } catch (error) {
        console.error('badges', error);
    }
    const byId = new Map(items.map((i) => [i.Id, badges(i)]));
    for (const [id, resolve] of batch) resolve(byId.get(id) || []);
}

export default function (host) {
    host.slot('card.badges', (el, item) => {
        if (!item || !item.Id || !['Movie', 'Episode', 'Video', 'MusicVideo'].includes(item.Type)) return;
        let gone = false;
        ask(host, item.Id).then((found) => {
            if (gone) return;
            el.textContent = '';
            el.append(...found.map((text) => Object.assign(document.createElement('span'), { className: 'badge-quality', textContent: text })));
        });
        return () => {
            gone = true;
            el.textContent = '';
        };
    });
}
