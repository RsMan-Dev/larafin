// Trailer played in a card while focus or the pointer stays on it: one at a time in the page.
const TYPES = ['Movie', 'Series', 'Episode'];
const KEY = /(?:youtube\.com\/(?:watch\?(?:.*&)?v=|embed\/)|youtu\.be\/)([\w-]{11})/;
const cache = new Map();
let active = null; // stops the trailer playing now
let conf = { delay: 1000, sound: true };

/** The first YouTube trailer of an item, already sorted by language on the server; '' when none. Cached by id. */
function trailer(host, id) {
    if (!cache.has(id)) {
        const key = host
            .api(`/Items?Ids=${id}&Fields=RemoteTrailers&EnableImages=false`)
            .then((r) => (r.ok ? r.json() : { Items: [] }))
            .then((body) => {
                const found = ((body.Items || [])[0] || {}).RemoteTrailers || [];
                const hit = found.map((t) => KEY.exec(t.Url || '')).find(Boolean);
                return hit ? hit[1] : '';
            })
            .catch((error) => (console.error('trailer', error), ''));
        cache.set(id, key);
    }
    return cache.get(id);
}

/** Commands the embedded player through its postMessage API. */
const command = (frame, func, args = []) => frame.contentWindow && frame.contentWindow.postMessage(JSON.stringify({ event: 'command', func, args }), '*');

// Seconds of playback before the video shows, muted until then: the embed ignores controls=0 and keeps its title and buttons up; measured gone by 4.1 s.
const REVEAL = 4.5;

// One player for the whole session: booting or removing YouTube's embed runs on the page's own thread and froze the remote for a third of a second
// at every card left. It parks paused and hidden, and the next trailer only loads another video into it.
let player = null;
// Card media the player sits over, null when parked; `frame` is the pending animation frame.
let target = null;
let frame = 0;

/** The player shown over `box` (document coordinates), playing `key` muted until its own chrome is gone. */
function show(box, key) {
    if (!player) {
        const frame = document.createElement('iframe');
        frame.src = `https://www.youtube-nocookie.com/embed/${key}?autoplay=1&mute=1&controls=0&disablekb=1&fs=0&modestbranding=1&playsinline=1&rel=0&iv_load_policy=3&cc_load_policy=0&enablejsapi=1&origin=${encodeURIComponent(location.origin)}`;
        frame.setAttribute('allow', 'autoplay; encrypted-media');
        frame.setAttribute('tabindex', '-1');
        frame.className = 'trailer-frame';
        player = { frame, key, started: 0 };
        addEventListener('message', (e) => {
            if (e.source !== frame.contentWindow) return;
            const info = ((typeof e.data === 'string' ? JSON.parse(e.data) : e.data) || {}).info;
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
        Object.assign(player, { key, started: 0 });
        command(player.frame, 'loadVideoById', [key]);
    }
    const { frame } = player;
    Object.assign(frame.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px`, height: `${box.height}px` });
    frame.classList.add('shown');
    setTimeout(() => player.key === key && !player.started && command(frame, 'playVideo'), 2500);
}

/** Re-anchors the player on its card after the row or the page has moved. */
function follow() {
    if (!player || !target || !target.isConnected || !player.frame.classList.contains('shown')) return;
    const r = target.getBoundingClientRect();
    Object.assign(player.frame.style, { left: `${r.left + scrollX}px`, top: `${r.top + scrollY}px`, width: `${r.width}px`, height: `${r.height}px` });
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

/**
 * Pointer screens: the whole card, picture and caption, grown over its neighbours from where it stands: an opaque panel in the body, so no row crops it
 * and the layout never moves. The focus stays on the card; `data-cursor-box` hands the panel the cursor.
 */
function panel(root) {
    const card = root.querySelector('.card-frame');
    const r = card.getBoundingClientRect();
    const all = root.getBoundingClientRect();
    const pop = Object.assign(document.createElement('div'), { className: 'trailer-pop', id: 'trailer-pop' });
    const media = Object.assign(document.createElement('div'), { className: 'trailer-media' });
    // The card's own picture, already decoded, shows at once; the backdrop comes over it.
    const poster = card.querySelector('img');
    if (poster) media.append(Object.assign(poster.cloneNode(), { className: 'trailer-backdrop', style: '' }));
    pop.append(media);
    if (card.nextElementSibling) pop.append(card.nextElementSibling.cloneNode(true));
    document.body.append(pop);
    const size = (w) => {
        pop.style.width = `${w}px`;
        media.style.height = `${Math.round((w * 9) / 16)}px`;
        return pop.offsetHeight;
    };
    let width = Math.round(Math.max(r.width * 1.4, Math.min((r.height * 16) / 9, r.width * 2.2)));
    // Tall enough to hide the whole card, caption included: a portrait card needs a wider panel.
    const caption = size(width) - Math.round((width * 9) / 16);
    width = Math.round(Math.min(innerWidth - 16, Math.max(width, ((all.height + 16 - caption) * 16) / 9)));
    const height = size(width);
    // Grown from the card's own edge on the side of its row it stands on, from its middle elsewhere, and kept inside the row on screen.
    const lane = root.closest('.scroller')?.getBoundingClientRect() ?? { left: 0, right: innerWidth, width: innerWidth };
    const lo = Math.max(8, lane.left);
    const hi = Math.min(innerWidth - 8, lane.right);
    const at = (all.left + all.width / 2 - lo) / (hi - lo);
    const from = at < 1 / 3 ? all.left : at > 2 / 3 ? all.right - width : all.left + (all.width - width) / 2;
    const left = Math.max(lo, Math.min(from, hi - width));
    const top = Math.min(Math.max(8, all.top + (all.height - height) / 2), innerHeight - height - 8);
    Object.assign(pop.style, { left: `${left + scrollX}px`, top: `${top + scrollY}px` });
    // It starts as the card itself, same place and size, then grows: transform only, composited.
    pop.style.transform = `translate(${all.left - left}px, ${all.top - top}px) scale(${all.width / width}, ${all.height / height})`;
    void pop.offsetWidth;
    pop.classList.add('open');
    pop.style.transform = '';
    root.dataset.cursorBox = pop.id;
    return { pop, media, box: { left: left + scrollX, top: top + scrollY, width, height: Math.round((width * 9) / 16) } };
}

export default function (host) {
    host.settings().then((s) => {
        conf = { delay: s.delay === undefined ? 1000 : Number(s.delay), sound: s.sound === undefined ? true : !!s.sound };
    });
    host.slot('card.media', (el, item) => {
        const root = el.closest('.group');
        if (!item || !root || !TYPES.includes(item.Type)) return;
        const id = item.Type === 'Episode' ? item.SeriesId : item.Id;
        if (!id) return;
        const backdrop = (item.BackdropImageTags || []).length || (item.ParentBackdropImageTags || []).length;
        let timer = 0;
        let pop = null;
        let live = false;
        let key = '';
        let playing = false;
        const unplay = () => {
            key = '';
            if (playing) park();
            if (pop) pop.remove();
            delete root.dataset.cursorBox;
            pop = null;
            playing = false;
            if (active === unplay) active = null;
        };
        const play = () => {
            timer = 0;
            trailer(host, id).then((found) => {
                if (!found || !live || playing || key) return;
                // TV rows open their own panel (Card.tsx); elsewhere the card grows into one here.
                let media = root.querySelector('.card-pop-media');
                if (!media && !root.querySelector('.card-frame')) return;
                if (active) active();
                active = unplay;
                key = found;
                if (!media) {
                    const made = panel(root);
                    pop = made.pop;
                    media = made.media;
                    if (backdrop) media.append(Object.assign(document.createElement('img'), { className: 'trailer-backdrop', alt: '', src: `/Items/${id}/Images/Backdrop?maxWidth=720` }));
                }
                target = media;
                media.classList.add('trailer-wait');
                const r = media.getBoundingClientRect();
                show({ left: r.left + scrollX, top: r.top + scrollY, width: r.width, height: r.height }, key);
                // The row may still scroll and the panel may still animate for 200 ms.
                requestAnimationFrame(follow);
                setTimeout(follow, 300);
                playing = true;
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
