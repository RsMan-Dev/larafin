// Trailer played in a card while focus or the pointer stays on it: one at a time in the page.
const TYPES = ['Movie', 'Series', 'Season', 'Episode'];
const KEY = /(?:youtube\.com\/(?:watch\?(?:.*&)?v=|embed\/)|youtu\.be\/)([\w-]{11})/;
const cache = new Map();
const asked = new Set(); // items already searched on YouTube in this page
let active = null; // stops the trailer playing now
let conf = { delay: 0, sound: true };

/** The trailers of an item: its local files first (`local:<Id>`), then its YouTube ones, already sorted by language on the server. Cached by id; a dead one leaves the list. */
function trailer(host, id) {
    if (!cache.has(id)) {
        const local = host
            .api(`/Items/${id}/LocalTrailers`)
            .then((r) => (r.ok ? r.json() : []))
            .then((items) => items.map((t) => `local:${t.Id}`))
            .catch((error) => (console.error('trailer', error), []));
        const youtube = host
            .api(`/Items?Ids=${id}&Fields=RemoteTrailers&EnableImages=false`)
            .then((r) => (r.ok ? r.json() : { Items: [] }))
            .then((body) => {
                const found = ((body.Items || [])[0] || {}).RemoteTrailers || [];
                return found.map((t) => KEY.exec(t.Url || '')).filter(Boolean).map((hit) => hit[1]);
            })
            .catch((error) => (console.error('trailer', error), []));
        const key = Promise.all([local, youtube]).then(([own, remote]) => [...own, ...remote]).then((all) => (all.length ? all : searched(host, id)));
        cache.set(id, key);
    }
    return cache.get(id);
}

/** A trailer YouTube's search finds for an item with none that plays, once per page; while the server searches, the next hover asks again. */
function searched(host, id) {
    asked.add(id);
    return host
        .api(`/extensions/${host.id}/youtube/search/${id}`)
        .then((r) => (r.status === 200 ? r.text() : (r.status === 202 && (asked.delete(id), cache.delete(id)), '')))
        .then((key) => (/^[\w-]{11}$/.test(key) ? [key] : []))
        .catch(() => []);
}

const ratios = new Map();
/** A video's width over its height, from YouTube's oEmbed: 4:3 and other shapes fill the panel too. 16:9 when unknown. Cached by key. */
function ratio(key) {
    if (!ratios.has(key))
        ratios.set(
            key,
            fetch(`https://www.youtube.com/oembed?format=json&url=${encodeURIComponent(`https://www.youtube.com/watch?v=${key}`)}`)
                // Private (403) or removed (404): null, the embed would show its error page without always saying so.
                .then((r) => (r.ok ? r.json() : r.status === 403 || r.status === 404 ? null : {}))
                .then((o) => (o === null ? null : o.width > 0 && o.height > 0 ? o.width / o.height : 16 / 9))
                .catch(() => 16 / 9),
        );
    return ratios.get(key);
}

/** Commands the embedded player through its postMessage API. */
const command = (frame, func, args = []) => frame.contentWindow && frame.contentWindow.postMessage(JSON.stringify({ event: 'command', func, args }), '*');

// Seconds of playback before the video shows, muted until then: the play icon the embed flashes in its middle as it starts.
const REVEAL = 1;
// The embed ignores controls=0 and keeps its title and logo up for 4 s, at its edges: bands this tall above and below the video carry them out of the clip.
const BAND = 64;

// One player for the whole session: booting or removing YouTube's embed runs on the page's own thread and froze the remote for a third of a second
// at every card left. It parks paused and hidden, and the next trailer only loads another video into it.
let player = null;
// Card media the player sits over, null when parked; `frame` is the pending animation frame.
let target = null;

/** The embed letterboxes the video in the frame's shape: a frame of the video's shape covering `b`, clipped to it with the panel's corners, fills it as its image does. */
function place(frame, b) {
    const k = (player && player.ratio) || 16 / 9;
    const w = Math.max(b.width, b.height * k);
    const h = w / k;
    const x = (w - b.width) / 2;
    const y = (h - b.height) / 2;
    Object.assign(frame.style, {
        left: `${b.left - x}px`,
        top: `${b.top - y - BAND}px`,
        width: `${w}px`,
        height: `${h + 2 * BAND}px`,
        clipPath: `inset(${y + BAND}px ${x}px round 1rem)`,
    });
}
let frame = 0;

/** The player shown over `box` (document coordinates), playing `key` muted until its own chrome is gone; `failed` when YouTube cannot play it. */
function show(box, key, failed) {
    if (!player) {
        const frame = document.createElement('iframe');
        frame.src = `https://www.youtube-nocookie.com/embed/${key}?autoplay=1&mute=1&controls=0&disablekb=1&fs=0&modestbranding=1&playsinline=1&rel=0&iv_load_policy=3&cc_load_policy=0&enablejsapi=1&origin=${encodeURIComponent(location.origin)}`;
        frame.setAttribute('allow', 'autoplay; encrypted-media');
        frame.setAttribute('tabindex', '-1');
        frame.className = 'trailer-frame';
        player = { frame, key, started: 0, failed };
        addEventListener('message', (e) => {
            if (e.source !== frame.contentWindow) return;
            const data = (typeof e.data === 'string' ? JSON.parse(e.data) : e.data) || {};
            // Removed, private or not embeddable: the next trailer, else none, instead of a wait that never ends.
            if (data.event === 'onError') return void (player.key && giveUp());
            const info = data.info;
            if (!info) return;
            // Parked before it was ready, it starts anyway: a hidden video would go on decoding.
            if (!player.key) return void (info.playerState === 1 && command(frame, 'pauseVideo'));
            if (info.videoData && info.videoData.video_id && info.videoData.video_id !== player.key) return;
            if (info.playerState === 0) command(frame, 'seekTo', [0, true]);
            if (info.playerState !== undefined) player.started = info.playerState === 1 ? player.started || (command(frame, 'unloadModule', ['captions']), Date.now()) : 0;
            // Most messages carry no time: they leave the picture as it is instead of hiding it again.
            const on = player.started > 0 && (info.currentTime === undefined ? frame.classList.contains('on') : info.currentTime >= REVEAL);
            // Sound and picture together: the sound comes on with the video.
            if (on && !frame.classList.contains('on') && conf.sound) command(frame, 'unMute');
            frame.classList.toggle('on', on);
            if (target) target.classList.toggle('trailer-wait', !on);
        });
        frame.addEventListener('load', () => frame.contentWindow && frame.contentWindow.postMessage(JSON.stringify({ event: 'listening' }), '*'));
        document.addEventListener('scroll', schedule, { capture: true, passive: true });
        addEventListener('resize', schedule);
        document.body.append(frame);
    } else {
        Object.assign(player, { key, started: 0, failed, ratio: 0 });
        command(player.frame, 'loadVideoById', [key]);
    }
    const { frame } = player;
    place(frame, box);
    frame.classList.add('shown');
    ratio(key).then((k) => player.key === key && (k === null ? giveUp() : ((player.ratio = k), follow())));
    setTimeout(() => player.key === key && !player.started && command(frame, 'playVideo'), 2500);
}

/** The embed's trailer failed: told once, though the embed and oEmbed may both say so. */
function giveUp() {
    const failed = player.failed;
    player.failed = null;
    if (failed) failed();
}

/** Re-anchors the player on its card after the row or the page has moved. */
function follow() {
    if (!player || !target || !target.isConnected || !player.frame.classList.contains('shown')) return;
    const r = target.getBoundingClientRect();
    place(player.frame, { left: r.left + scrollX, top: r.top + scrollY, width: r.width, height: r.height });
}

/** One follow per frame however many scroll or resize events arrive. */
function schedule() {
    if (!target || frame) return;
    frame = requestAnimationFrame(() => {
        frame = 0;
        follow();
    });
}

/** Back to its parking: paused, silent, hidden. */
function park() {
    if (target) target.classList.remove('trailer-wait');
    target = null;
    if (!player) return;
    command(player.frame, 'pauseVideo');
    command(player.frame, 'mute');
    player.key = '';
    player.started = 0;
    player.frame.classList.remove('on', 'shown');
}

/** The trailer as the server keeps it, a plain video in the card: none of the embed's chrome, no embed to boot. 'gone' when
 * YouTube no longer has it; null while the server is still fetching it or cannot, the embed then plays it; else the undo.
 * `still` says the card still wants it. */
async function local(host, media, key, still) {
    const answer = await host.api(`/extensions/${host.id}/youtube/${key}`).catch(() => null);
    if (answer && answer.status === 404) return 'gone';
    if (!answer || answer.status !== 200 || !still()) return null;
    const blob = await answer.blob().catch(() => null);
    if (!blob || !still()) return null;
    const url = URL.createObjectURL(blob);
    const video = playVideo(media, url);
    return () => (video.remove(), URL.revokeObjectURL(url));
}

/** A video playing in the card at once, as the server or a blob gives it; sound needs a gesture on the page, else muted. */
function playVideo(media, src) {
    const video = document.createElement('video');
    Object.assign(video, { src, loop: true, muted: !conf.sound, playsInline: true, className: 'trailer-video' });
    video.addEventListener('playing', () => (media.classList.remove('trailer-wait'), video.classList.add('on')), { once: true });
    media.append(video);
    video.play().catch(() => ((video.muted = true), video.play().catch(() => {})));
    return video;
}

export default function (host) {
    host.settings().then((s) => {
        conf = { delay: s.delay === undefined ? 0 : Number(s.delay), sound: s.sound === undefined ? true : !!s.sound };
    });
    host.slot('card.media', (el, item) => {
        const root = el.closest('.group');
        if (!item || !root || !TYPES.includes(item.Type)) return;
        // A season or an episode stands for its series away from it (the latest rows); on the series' own pages it is a child, and plays nothing.
        const child = item.Type === 'Season' || item.Type === 'Episode';
        if (child && [item.SeriesId, item.SeasonId, item.ParentId].some((p) => p && location.pathname.includes(p))) return;
        const id = child ? item.SeriesId : item.Id;
        if (!id) return;
        let timer = 0;
        let live = false;
        let key = '';
        let playing = false;
        let drop = null;
        const unplay = () => {
            key = '';
            if (drop) drop();
            drop = null;
            if (playing) park();
            playing = false;
            if (active === unplay) active = null;
        };
        const play = () => {
            timer = 0;
            trailer(host, id)
                // Trailers found gone on an earlier hover leave the list empty: YouTube's search comes next.
                .then((keys) => (keys.length || asked.has(id) ? keys : searched(host, id).then((more) => (keys.push(...more), keys))))
                .then((keys) => {
                if (!keys.length || !live || playing || key) return;
                const media = root.querySelector('.card-pop-media');
                if (!media) return;
                if (active) active();
                active = unplay;
                key = keys[0];
                target = media;
                media.classList.add('trailer-wait');
                const box = () => {
                    const r = media.getBoundingClientRect();
                    return { left: r.left + scrollX, top: r.top + scrollY, width: r.width, height: r.height };
                };
                // Each trailer is tried as a kept video first, then in the embed; a gone one, or one the embed refuses, gives way to the next.
                const attempt = () => {
                    const wanted = key;
                    const still = () => key === wanted && live;
                    if (wanted.startsWith('local:')) {
                        const video = playVideo(media, host.url(`/Videos/${wanted.slice(6)}/stream?static=true`));
                        drop = () => video.remove();
                        video.addEventListener('error', () => still() && ((drop = null), video.remove(), fail()), { once: true });
                        return;
                    }
                    local(host, media, key, still).then((got) => {
                        if (typeof got === 'function') return still() ? ((drop = got), player && player.key && (park(), (target = media))) : got();
                        if (!still()) return;
                        if (got === 'gone') return fail();
                        show(box(), key, fail);
                    });
                };
                const fail = () => {
                    keys.splice(keys.indexOf(key), 1);
                    if (!playing) return unplay();
                    if (keys.length) return (key = keys[0]), attempt();
                    // Every trailer TMDB gave is gone: YouTube's search may still find one.
                    if (asked.has(id)) return unplay();
                    searched(host, id).then((more) => (more.length && playing && live ? (keys.push(...more), (key = keys[0]), attempt()) : unplay()));
                };
                attempt();
                playing = true;
                // The panel opens and the row makes room for it over 200 ms: the player follows them frame by frame.
                const until = performance.now() + 400;
                const track = () => (follow(), target === media && performance.now() < until && requestAnimationFrame(track));
                requestAnimationFrame(track);
            });
        };
        const enter = () => {
            live = true;
            clearTimeout(timer);
            if (!playing) timer = setTimeout(play, conf.delay);
        };
        const leave = (e) => {
            if (root.contains(e.relatedTarget)) return;
            live = false;
            clearTimeout(timer);
            unplay();
        };
        const events = { focusin: enter, mouseenter: enter, focusout: leave, mouseleave: leave };
        for (const name in events) root.addEventListener(name, events[name]);
        return () => {
            live = false;
            clearTimeout(timer);
            unplay();
            for (const name in events) root.removeEventListener(name, events[name]);
        };
    });
}
