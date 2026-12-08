// Trailer played in a card while focus or the pointer stays on it: one at a time in the page.
const TYPES = ['Movie', 'Series', 'Episode'];
const KEY = /(?:youtube\.com\/(?:watch\?(?:.*&)?v=|embed\/)|youtu\.be\/)([\w-]{11})/;
const cache = new Map();
let active = null; // stops the trailer playing now
let conf = { delay: 1500, sound: false };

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

/** The iframe covering the card without bands: 16:9 at least as wide as the card, centred and cropped. */
function mount(el, key) {
    el.style.overflow = 'hidden';
    const frame = document.createElement('iframe');
    frame.src = `https://www.youtube-nocookie.com/embed/${key}?autoplay=1&mute=${conf.sound ? 0 : 1}&controls=0&modestbranding=1&playsinline=1&rel=0&iv_load_policy=3&loop=1&playlist=${key}`;
    frame.setAttribute('allow', 'autoplay; encrypted-media');
    frame.setAttribute('tabindex', '-1');
    frame.className = 'trailer-frame';
    frame.style.width = `${Math.max(el.clientWidth, (el.clientHeight * 16) / 9)}px`;
    frame.addEventListener('load', () => setTimeout(() => frame.classList.add('on'), 800));
    el.append(frame);
    return frame;
}

/** Brings the card's right edge into its row when the grown card sticks out. */
function fit(root) {
    const row = root.closest('.scroller');
    const over = row ? root.getBoundingClientRect().right - row.getBoundingClientRect().right : 0;
    if (over > 0) row.scrollLeft += over;
}

export default function (host) {
    host.settings().then((s) => {
        conf = { delay: s.delay === undefined ? 1500 : Number(s.delay), sound: !!s.sound };
    });
    host.slot('card.media', (el, item) => {
        const root = el.closest('.group');
        if (!item || !root || !TYPES.includes(item.Type)) return;
        const id = item.Type === 'Episode' ? item.SeriesId : item.Id;
        if (!id) return;
        const backdrop = (item.BackdropImageTags || []).length || (item.ParentBackdropImageTags || []).length;
        let timer = 0;
        let grow = 0;
        let live = false;
        let key = '';
        let frame = null;
        let pic = null;
        const show = () => {
            clearTimeout(grow);
            grow = 0;
            if (frame || !key) return;
            frame = mount(el, key);
            fit(root);
        };
        const unplay = () => {
            clearTimeout(grow);
            grow = 0;
            key = '';
            if (frame) frame.remove();
            if (pic) pic.remove();
            frame = pic = null;
            root.removeAttribute('data-trailer');
            if (active === unplay) active = null;
        };
        const play = () => {
            timer = 0;
            trailer(host, id).then((found) => {
                if (!found || !live || frame || key) return;
                if (active) active();
                active = unplay;
                key = found;
                root.setAttribute('data-trailer', '');
                if (backdrop) {
                    pic = Object.assign(document.createElement('img'), { className: 'trailer-backdrop', alt: '', src: `/Items/${id}/Images/Backdrop?maxWidth=960` });
                    el.append(pic);
                }
                grow = setTimeout(show, 320);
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
        const onEnd = (e) => {
            if (e.target === root && e.propertyName === 'width') show();
        };
        const events = { focusin: enter, mouseenter: enter, focusout: leave, mouseleave: leave, transitionend: onEnd };
        for (const name in events) root.addEventListener(name, events[name]);
        return () => {
            live = false;
            clearTimeout(timer);
            unplay();
            for (const name in events) root.removeEventListener(name, events[name]);
        };
    });
}
