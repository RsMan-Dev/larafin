// Playback chip: how the server would hand the item to this screen. Jellyfin answers PlaybackInfo per item,
// so the answers are cached per id and at most two requests run at once.
const cache = new Map();
const queued = [];
let profile = null;
let running = 0;

function turn() {
    return new Promise((go) => {
        if (running < 2) {
            running++;
            go();
        } else {
            queued.push(go);
        }
    });
}

function release() {
    if (queued.length) queued.shift()();
    else running--;
}

async function load(host, id) {
    profile = profile || host.deviceProfile();
    const body = JSON.stringify({ DeviceProfile: await profile });
    await turn();
    try {
        const r = await host.api(`/Items/${id}/PlaybackInfo`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body });
        if (!r.ok) return null;
        return ((await r.json()).MediaSources || [])[0] || null;
    } finally {
        release();
    }
}

const chip = (text, title) => Object.assign(document.createElement('span'), { className: 'badge-playback', textContent: text, title });

export default {
    key: 'playback',
    corner: 'tr',
    fields: [],
    types: ['Movie', 'Episode', 'Video'],
    chips(item, settings, ctx) {
        if (!cache.has(item.Id)) cache.set(item.Id, load(ctx.host, item.Id));
        return cache.get(item.Id).then((source) => {
            if (!source || source.SupportsDirectPlay) return [];
            return source.SupportsDirectStream ? [chip('Remux', ctx.host.t('playback.notDirectPlay'))] : [chip('Transcode', '')];
        });
    },
};
