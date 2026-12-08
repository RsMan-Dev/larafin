// Trailer played in a card while focus or the pointer stays on it: one at a time in the page.
const TYPES = ['Movie', 'Series', 'Episode'];
const KEY = /(?:youtube\.com\/(?:watch\?(?:.*&)?v=|embed\/)|youtu\.be\/)([\w-]{11})/;
const cache = new Map();
let active = null; // stops the trailer playing now
let conf = { delay: 1500, sound: true };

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
const command = (frame, func, args = []) => frame.contentWindow?.postMessage(JSON.stringify({ event: 'command', func, args }), '*');

// Seconds of playback before the video shows: the TV embed ignores controls=0 and keeps its title and buttons up until about 5 s.
const REVEAL = 6;

/** The iframe covering `box` without bands, hidden until YouTube's own chrome is gone. */
function mount(box, key) {
    const frame = document.createElement('iframe');
    frame.src = `https://www.youtube-nocookie.com/embed/${key}?autoplay=1&mute=${conf.sound ? 0 : 1}&controls=0&disablekb=1&fs=0&modestbranding=1&playsinline=1&rel=0&iv_load_policy=3&cc_load_policy=0&loop=1&playlist=${key}&enablejsapi=1&origin=${encodeURIComponent(location.origin)}`;
    frame.setAttribute('allow', 'autoplay; encrypted-media');
    frame.setAttribute('tabindex', '-1');
    frame.className = 'trailer-frame';
    let started = 0;
    const listen = (e) => {
        if (e.source !== frame.contentWindow) return;
        const info = (typeof e.data === 'string' ? JSON.parse(e.data) : e.data)?.info;
        if (!info) return;
        if (info.playerState !== undefined) started = info.playerState === 1 ? started || (command(frame, 'unloadModule', ['captions']), Date.now()) : 0;
        frame.classList.toggle('on', started > 0 && (info.currentTime ?? 0) >= REVEAL);
    };
    addEventListener('message', listen);
    frame.addEventListener('load', () => {
        frame.contentWindow?.postMessage(JSON.stringify({ event: 'listening' }), '*');
        // Autoplay with sound refused: play muted rather than not at all.
        setTimeout(() => started || (command(frame, 'mute'), command(frame, 'playVideo')), 2500);
    });
    box.append(frame);
    return () => (removeEventListener('message', listen), frame.remove());
}

/**
 * The whole card, picture and caption, grown over its neighbours from where it stands: an opaque panel in the body, so no row crops it
 * and the layout never moves. The focus stays on the card; `data-cursor-box` hands the panel the cursor.
 */
function panel(root) {
    const card = root.querySelector('.card-frame');
    const r = card.getBoundingClientRect();
    const all = root.getBoundingClientRect();
    const width = Math.round(Math.max(r.width * 1.4, Math.min((r.height * 16) / 9, r.width * 2.2)));
    const pop = Object.assign(document.createElement('div'), { className: 'trailer-pop', id: 'trailer-pop' });
    const media = Object.assign(document.createElement('div'), { className: 'trailer-media' });
    media.style.height = `${Math.round((width * 9) / 16)}px`;
    pop.style.width = `${width}px`;
    pop.append(media);
    if (card.nextElementSibling) pop.append(card.nextElementSibling.cloneNode(true));
    document.body.append(pop);
    const height = pop.offsetHeight;
    const left = Math.min(Math.max(8, all.left + (all.width - width) / 2), innerWidth - width - 8);
    const top = Math.min(Math.max(8, all.top + (all.height - height) / 2), innerHeight - height - 8);
    Object.assign(pop.style, { left: `${left + scrollX}px`, top: `${top + scrollY}px` });
    // From the card's place and width to the panel's: transform and opacity only, composited.
    pop.style.transform = `translate(${all.left - left}px, ${all.top - top}px) scale(${all.width / width})`;
    pop.style.opacity = '0';
    void pop.offsetWidth;
    pop.classList.add('open');
    pop.style.transform = pop.style.opacity = '';
    root.dataset.cursorBox = pop.id;
    return { pop, media };
}

export default function (host) {
    host.settings().then((s) => {
        conf = { delay: s.delay === undefined ? 1500 : Number(s.delay), sound: s.sound === undefined ? true : !!s.sound };
    });
    host.slot('card.media', (el, item) => {
        const root = el.closest('.group');
        if (!item || !root || !TYPES.includes(item.Type)) return;
        const id = item.Type === 'Episode' ? item.SeriesId : item.Id;
        if (!id) return;
        const backdrop = (item.BackdropImageTags || []).length || (item.ParentBackdropImageTags || []).length;
        let timer = 0;
        let live = false;
        let key = '';
        let frame = null;
        let pop = null;
        const unplay = () => {
            key = '';
            if (frame) frame();
            if (pop) pop.remove();
            delete root.dataset.cursorBox;
            frame = pop = null;
            if (active === unplay) active = null;
        };
        const play = () => {
            timer = 0;
            trailer(host, id).then((found) => {
                if (!found || !live || frame || key) return;
                if (active) active();
                active = unplay;
                key = found;
                const made = panel(root);
                pop = made.pop;
                if (backdrop) made.media.append(Object.assign(document.createElement('img'), { className: 'trailer-backdrop', alt: '', src: `/Items/${id}/Images/Backdrop?maxWidth=720` }));
                frame = mount(made.media, key);
            });
        };
        const enter = () => {
            live = true;
            clearTimeout(timer);
            if (!frame) timer = setTimeout(play, conf.delay);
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
