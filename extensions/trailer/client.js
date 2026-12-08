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

/** The iframe covering `box` without bands, hidden until it has played 3 s: YouTube shows its controls and title until then. */
function mount(box, key) {
    const frame = document.createElement('iframe');
    frame.src = `https://www.youtube-nocookie.com/embed/${key}?autoplay=1&mute=${conf.sound ? 0 : 1}&controls=0&disablekb=1&fs=0&modestbranding=1&playsinline=1&rel=0&iv_load_policy=3&cc_load_policy=0&loop=1&playlist=${key}&enablejsapi=1&origin=${encodeURIComponent(location.origin)}`;
    frame.setAttribute('allow', 'autoplay; encrypted-media');
    frame.setAttribute('tabindex', '-1');
    frame.className = 'trailer-frame';
    frame.style.width = `${Math.max(box.clientWidth, (box.clientHeight * 16) / 9)}px`;
    let started = 0;
    const listen = (e) => {
        if (e.source !== frame.contentWindow) return;
        const info = (typeof e.data === 'string' ? JSON.parse(e.data) : e.data)?.info;
        if (!info) return;
        if (info.playerState !== undefined) started = info.playerState === 1 ? started || (command(frame, 'unloadModule', ['captions']), Date.now()) : 0;
        frame.classList.toggle('on', started > 0 && (info.currentTime ?? 0) >= 3);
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

/** A panel over the card, the card's height and 16:9 wide, kept inside its row: it covers its neighbours, the layout never moves. */
function panel(root) {
    const card = root.querySelector('.card-frame');
    const pop = document.createElement('div');
    pop.className = 'trailer-pop';
    pop.setAttribute('data-cursor-box', '');
    const height = card.offsetHeight;
    const width = Math.max(card.offsetWidth, (height * 16) / 9);
    const at = card.getBoundingClientRect();
    const row = (root.closest('.scroller') || document.documentElement).getBoundingClientRect();
    let left = card.offsetLeft - (width - card.offsetWidth) / 2;
    const over = Math.max(0, row.left - (at.left + left - card.offsetLeft)) - Math.max(0, at.left + left - card.offsetLeft + width - Math.min(row.right, innerWidth));
    left += over;
    Object.assign(pop.style, { top: `${card.offsetTop}px`, left: `${left}px`, width: `${width}px`, height: `${height}px` });
    root.append(pop);
    return pop;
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
                pop = panel(root);
                if (backdrop) pop.append(Object.assign(document.createElement('img'), { className: 'trailer-backdrop', alt: '', src: `/Items/${id}/Images/Backdrop?maxWidth=720` }));
                frame = mount(pop, key);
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
