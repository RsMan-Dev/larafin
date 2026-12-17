// Trailer played in a card while focus or the pointer stays on it: one at a time in the page.
const refill = (el, ...nodes) => {
    while (el.firstChild) el.removeChild(el.firstChild);
    nodes.forEach((n) => el.appendChild(n));
};

const TYPES = ['Movie', 'Series', 'Season', 'Episode'];
const cache = new Map();
const failed = new Set(); // trailers that would not play in this page
let active = null; // stops the trailer playing now
let conf = { delay: 0, sound: true };
const DEBOUNCE = 400; // ms on a card before its trailer is asked for

// Chrome only allows sound after a gesture on the page: one listener for the whole page runs what waits for it, and while
// sound is held back a hint over the trailer's card says a click or a key brings it.
const waiting = [];
let hint = null;
let say = '';
function gesture(e) {
    // On the hint its own click ends it: gone at the press, the click would fall on the card under it.
    if (!e || e.target !== hint) dropHint();
    waiting.splice(0).forEach((fn) => fn());
}
addEventListener('pointerdown', gesture, true);
addEventListener('keydown', gesture, true);
function dropHint(within) {
    if (hint && (!within || within.contains(hint))) (hint.remove(), (hint = null));
}
/** `fn` at the next gesture; the hint over `where`: the card's media, or the YouTube player, in the body over the card. */
function onGesture(fn, where) {
    waiting.push(fn);
    if (!say || !where || (hint && hint.parentNode === where)) return;
    dropHint();
    hint = Object.assign(document.createElement('button'), { type: 'button', className: 'trailer-hint', textContent: say });
    // The press that brings the sound goes no further: the card would open its item.
    const swallow = (e) => (e.preventDefault(), e.stopPropagation());
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup']) hint.addEventListener(type, swallow);
    hint.addEventListener('click', (e) => (swallow(e), dropHint()));
    if (where.tagName !== 'IFRAME') return void where.append(hint);
    hint.over = where;
    hint.classList.add('over');
    document.body.append(hint);
    placeHint();
}
/** The hint in the middle of the player's visible part, which moves with its card. */
function placeHint() {
    if (!hint || !hint.over) return;
    const r = (target || hint.over).getBoundingClientRect();
    Object.assign(hint.style, { left: `${r.left + r.width / 2}px`, top: `${r.top + r.height / 2}px`, bottom: 'auto', transform: 'translate(-50%, -50%)', maxWidth: `${r.width - 24}px` });
}
const activated = () => !!(navigator.userActivation && navigator.userActivation.hasBeenActive);

/** The trailer the extension's route picks for an item: `local:<Id>` for a file of its own, else a YouTube key; null when
 * there is none or, unless `wait`, while the server searches YouTube (the next hover asks again). One request per item:
 * its answer is kept, a search in progress is not. */
function resolve(host, id, wait = false, remote = false) {
    if (remote || !cache.has(id)) {
        const ask = async () => {
            for (let tries = 0; tries < (wait ? 20 : 1); tries++) {
                if (tries) await new Promise((done) => setTimeout(done, 3000));
                const answer = await host.api(`/extensions/${host.id}/youtube/trailer/${id}${remote ? '?remote=1' : ''}`).catch(() => null);
                if (answer && answer.status === 202) continue;
                if (answer && answer.status === 200) return answer.text();
                if (answer && answer.status === 404) return null;
                break;
            }
            cache.delete(id);
            return null;
        };
        cache.set(id, ask());
    }
    return cache.get(id);
}

const ratios = new Map();
/** A video's width over its height, from YouTube's oEmbed: 4:3 and other shapes fill the panel too. 16:9 when unknown. Cached by key. */
function ratio(key) {
    if (!ratios.has(key))
        ratios.set(
            key,
            fetch(`https://www.youtube.com/oembed?format=json&url=${encodeURIComponent(`https://www.youtube.com/watch?v=${key}`)}`)
                // Not embeddable (401), private (403) or removed (404): null, the embed would show its error page without always saying so.
                .then((r) => (r.ok ? r.json() : [401, 403, 404].includes(r.status) ? null : {}))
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
            if (on && !frame.classList.contains('on') && conf.sound) {
                // Unmuted before any gesture, YouTube pauses the video for good (the endless wait): the sound waits for the first one.
                if (activated()) command(frame, 'unMute');
                else onGesture(() => frame.classList.contains('on') && command(frame, 'unMute'), frame);
            }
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
    place(player.frame, { left: r.left, top: r.top, width: r.width, height: r.height });
    placeHint();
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
    if (hint && hint.over) dropHint();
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
 * YouTube no longer has it; null when the server cannot get it (or not within 30 s), the embed then plays it; else the undo.
 * `still` says the card still wants it. */
async function local(host, media, key, still) {
    const path = `/extensions/${host.id}/youtube/${key}`;
    // HEAD only says whether it is there: the video reads it in ranges and starts on its first bytes, not after the whole file.
    // While yt-dlp fetches it (a few seconds), asked again every 250 ms (it shows up when ready, not up to a second later): the embed only for a copy the server cannot get.
    let answer = null;
    for (let tries = 0; tries < 120 && still(); tries++) {
        if (tries) await new Promise((done) => setTimeout(done, 250));
        answer = await host.api(path, { method: 'HEAD' }).catch(() => null);
        if (!answer || answer.status !== 202) break;
    }
    if (answer && answer.status === 404) return 'gone';
    if (!answer || answer.status !== 200 || !still()) return null;
    const video = playVideo(media, host.url(path));
    return () => discard(video);
}

/** A video playing in the card at once, as the server streams it; sound needs a gesture on the page, else muted. */
/** A trailer let go: stopped and emptied of its source, so the browser's media keys and its cache no longer hold it. */
function discard(video) {
    video.pause();
    video.removeAttribute('src');
    video.load();
    video.remove();
}

function playVideo(media, src) {
    const video = document.createElement('video');
    Object.assign(video, { src, loop: true, muted: !conf.sound, playsInline: true, className: 'trailer-video' });
    video.addEventListener('playing', () => (media.classList.remove('trailer-wait'), video.classList.add('on')), { once: true });
    media.append(video);
    const unmute = () => {
        if (!video.isConnected) return;
        video.muted = false;
        if (video.paused) {
            video.muted = true;
            video.play().catch(() => {});
            onGesture(unmute, media);
        }
    };
    video.play().catch(() => ((video.muted = true), video.play().catch(() => {}), onGesture(unmute, media)));
    return video;
}

/** The trailer of item `id` in a dialog of the app, as the cards play it, each falling to the next as it fails: a file of
 * the item's own in a video, then the copy yt-dlp keeps on the server, then YouTube's embed; a gone trailer gives way to
 * the next the route picks. */
function popup(host, id, first) {
    const el = document.body.appendChild(document.createElement('div'));
    const box = Object.assign(document.createElement('div'), { className: 'trailer-popup trailer-wait' });
    // Focus inside YouTube's frame keeps Escape from the dialog: a close button, focused first, is the way out by remote too.
    const button = Object.assign(document.createElement('button'), { type: 'button', className: 'btn', textContent: host.t('close'), autofocus: true });
    let closed = false;
    let undo = () => {};
    const close = () => ((closed = true), el.querySelectorAll('video').forEach(discard), undo(), el.remove());
    button.addEventListener('click', close);
    undo = host.mount(el, host.ui.Dialog, { label: host.t('popup'), wide: true, onClose: close, children: box, footer: button });
    const dialog = el.querySelector('dialog');
    if (dialog) dialog.style.maxWidth = 'none';
    const show = (node) => (refill(box, node), box.classList.remove('trailer-wait'), node);
    const video = (src, broken) => {
        const v = show(Object.assign(document.createElement('video'), { src, controls: true, autoplay: true, muted: !conf.sound }));
        v.addEventListener('error', () => !closed && broken(), { once: true });
    };
    const embed = (key) => {
        const frame = document.createElement('iframe');
        frame.src = `https://www.youtube-nocookie.com/embed/${key}?autoplay=1&mute=${conf.sound ? 0 : 1}&playsinline=1&rel=0&iv_load_policy=3&modestbranding=1`;
        frame.setAttribute('allow', 'autoplay; encrypted-media; fullscreen');
        frame.setAttribute('allowfullscreen', '');
        show(frame);
    };
    const next = (key) => {
        failed.add(key);
        cache.delete(id);
        resolve(host, id, true, key.startsWith('local:')).then((k) => !closed && (k && !failed.has(k) ? attempt(k) : close()));
    };
    const attempt = async (key) => {
        if (key.startsWith('local:')) return video(host.url(`/Videos/${key.slice(6)}/stream?static=true`), () => next(key));
        // The server's copy while yt-dlp fetches it, for 30 s at most: past that, or when it cannot, the embed.
        for (let tries = 0; tries < 120 && !closed; tries++) {
            if (tries) await new Promise((done) => setTimeout(done, 250));
            const path = `/extensions/${host.id}/youtube/${key}`;
            const answer = await host.api(path, { method: 'HEAD' }).catch(() => null);
            if (closed || !answer || answer.status === 202) continue;
            if (answer.status === 404) return next(key);
            if (answer.status !== 200) break;
            return video(host.url(path), () => embed(key));
        }
        if (!closed) embed(key);
    };
    attempt(first);
}

export default function (host) {
    // The details' trailer action: the trailer the extension's route picks, played in a dialog; no button when there is none.
    host.filter('item.action', (action, item) => {
        if (action.id !== 'trailer' || !item || !['Movie', 'Series'].includes(item.Type)) return action;
        const key = resolve(host, item.Id, true);
        return { ...action, available: key.then(Boolean), run: () => key.then((k) => k && popup(host, item.Id, k)) };
    });
    say = host.t('muted');
    host.settings().then((s) => {
        conf = { delay: s.delay === undefined ? 0 : Number(s.delay), sound: s.sound === undefined ? true : !!s.sound };
    });
    host.slot('card.media', (el, item) => hover(host, el.closest('.group'), item, (root) => root.querySelector('.card-pop-media'), true));
    // The home's spotlight: the kept video only, in the slide under its text; YouTube's embed would sit over the text and the buttons.
    host.slot('spotlight.media', (el, item) => hover(host, el.closest('.spotlight-slide'), item, () => el, false));
}

/** Plays the trailer of `item` in `find(root)` while the pointer or the focus stays on `root`; `embed`: YouTube's embed
 * when the server has no copy. Returns the undo. */
function hover(host, root, item, find, embed) {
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
        dropHint(root);
        if (drop) drop();
        drop = null;
        if (playing) park();
        playing = false;
        if (active === unplay) active = null;
    };
    const play = () => {
        timer = 0;
        resolve(host, id, true).then((first) => {
            if (!first || failed.has(first) || !live || playing || key) return;
            const media = find(root);
            if (!media) return;
            if (active) active();
            active = unplay;
            key = first;
            target = media;
            media.classList.add('trailer-wait');
            const box = () => {
                const r = media.getBoundingClientRect();
                return { left: r.left, top: r.top, width: r.width, height: r.height };
            };
            // Each trailer is tried as a kept video first, then in the embed; a gone one, or one the embed refuses, gives way to the next.
            const attempt = () => {
                const wanted = key;
                const still = () => key === wanted && live;
                if (wanted.startsWith('local:')) {
                    const video = playVideo(media, host.url(`/Videos/${wanted.slice(6)}/stream?static=true`));
                    drop = () => discard(video);
                    video.addEventListener('error', () => still() && ((drop = null), discard(video), fail()), { once: true });
                    return;
                }
                local(host, media, key, still).then((got) => {
                    if (typeof got === 'function') return still() ? ((drop = got), player && player.key && (park(), (target = media))) : got();
                    if (!still()) return;
                    if (got === 'gone') return fail();
                    if (!embed) return unplay();
                    show(box(), key, fail);
                });
            };
            // The server marks a gone video: asked again, its route picks the next trailer.
            const fail = () => {
                failed.add(key);
                cache.delete(id);
                if (!playing) return unplay();
                resolve(host, id, false, key.startsWith('local:')).then((next) => (next && !failed.has(next) && playing && live ? ((key = next), attempt()) : unplay()));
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
        // A card only passed over starts nothing: yt-dlp runs for the cards the user stops on.
        if (!playing) timer = setTimeout(play, Math.max(conf.delay, DEBOUNCE));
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
}
