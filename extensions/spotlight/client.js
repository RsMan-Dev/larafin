// The carousel at the top of the home: the server picks the titles, this draws them over their backdrops and turns them
// every `interval_seconds`. It pauses under the pointer or the focus, and does not turn by itself for reduced motion.

const el = (tag, attrs = {}, ...kids) => {
    const node = document.createElement(tag);
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, v);
    node.append(...kids);
    return node;
};

// The play link is the card's own: the same href, ticks and media, handled by the same router and play hook.
const link = (host, href, label, attrs = {}) => {
    const holder = el('span', { class: 'contents' });
    host.mount(holder, host.ui.Link, { href, class: 'btn', 'data-nav': '', ...attrs, children: label });
    return holder;
};

// Over the backdrop, under the text: other extensions draw there (the trailer plays in it while the slide is hovered or focused).
// Mounted once inside its slide: a trailer finds the slide it plays for from the slot.
function media(host, item, slide) {
    const holder = el('div', { class: 'contents' });
    slide.insertBefore(holder, slide.querySelector('.spotlight-text'));
    host.mount(holder, host.ui.Slot, { name: 'spotlight.media', ctx: item, class: 'spotlight-media' });
    return slide;
}

function slide(host, item, n, total) {
    const logo = item.ImageTags && item.ImageTags.Logo;
    const meta = [item.ProductionYear, item.CommunityRating && `★ ${Number(item.CommunityRating).toFixed(1)}`, ...(item.Genres || []).slice(0, 3)]
        .filter(Boolean)
        .map((text) => el('span', { class: 'spotlight-pill' }, String(text)));
    const title = logo ? el('img', { class: 'spotlight-logo', 'data-src': host.url(`/Items/${item.Id}/Images/Logo?maxWidth=600`), loading: 'lazy', alt: item.Name }) : el('h2', { class: 'spotlight-title' }, item.Name);
    return media(host, item, el('div', { class: 'spotlight-slide', role: 'group', 'aria-roledescription': 'slide', 'aria-label': `${n} / ${total}` },
        el('img', { class: 'spotlight-art', 'data-src': host.url(`/Items/${item.Id}/Images/Backdrop?maxWidth=1920`), loading: 'lazy', alt: '' }),
        el('div', { class: 'spotlight-text' },
            title,
            el('p', { class: 'spotlight-meta' }, ...meta),
            el('p', { class: 'spotlight-overview' }, item.Overview || ''),
            el('div', { class: 'spotlight-actions' },
                link(host, `/web/items/${item.Id}/play`, host.t('play'), { class: 'btn spotlight-play', tabindex: '-1', 'data-nav': undefined, 'data-ticks': item.UserData && item.UserData.PlaybackPositionTicks, 'data-media': item.MediaType }),
                link(host, `/web/items/${item.Id}`, host.t('details'), { class: 'btn spotlight-details', 'data-nav-align': 'bottom' })))));
}

export default function (host) {
    const root = el('section', { class: 'spotlight', 'aria-roledescription': 'carousel', 'aria-label': host.t('label'), hidden: '' });
    const reduced = matchMedia('(prefers-reduced-motion: reduce)');
    let start = () => {}; // turns the slides; set once they are drawn, and run again each time the home draws the carousel
    // Last of the home filters, so it stays first whatever the recommendations reorder.
    host.filter('home.sections', (entries) => [{ key: 'spotlight', section: 'spotlight', view: () => (start(), root) }, ...entries], 200);

    Promise.all([host.settings(), host.fetch('/items').then((r) => (r.ok ? r.json() : []))]).then(([settings, items]) => {
        if (!items.length) return;
        const slides = items.map((item, i) => slide(host, item, i + 1, items.length));
        let at = 0;
        const show = (n) => {
            const was = slides[at];
            at = (n + slides.length) % slides.length;
            // A hidden slide gets no mouseleave, a slide shown under the pointer no mouseenter: told here, its trailer stops or starts.
            if (was !== slides[at]) {
                was.dispatchEvent(new Event('mouseleave'));
                if (root.matches(':hover')) slides[at].dispatchEvent(new Event('mouseenter'));
            }
            slides.forEach((s, i) => {
                s.classList.toggle('on', i === at);
                s.setAttribute('aria-hidden', String(i !== at));
                // The keyboard and the remote reach the details only; the play link and the arrows are the pointer's.
                for (const a of s.querySelectorAll('a.spotlight-details')) a.setAttribute('tabindex', i === at ? '0' : '-1');
                if (i === at || i === (at + 1) % slides.length) {
                    for (const img of s.querySelectorAll('img[data-src]')) {
                        img.setAttribute('src', img.getAttribute('data-src'));
                        img.removeAttribute('data-src');
                    }
                }
            });
        };
        const arrow = (label, step) => Object.assign(el('button', { type: 'button', class: 'icon icon-button spotlight-arrow', tabindex: '-1', 'aria-label': label }, el('span', { class: 'material-icons', 'aria-hidden': 'true' }, step < 0 ? 'chevron_left' : 'chevron_right')), { onclick: () => show(at + step) });
        root.append(...slides, arrow(host.t('previous'), -1), arrow(host.t('next'), 1));
        // Left and Right on the details turn the slides, the focus staying on the details of the one shown.
        root.addEventListener('keydown', (e) => {
            const step = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
            if (!step || !e.target.closest('.spotlight-details')) return;
            e.preventDefault();
            e.stopPropagation();
            show(at + step);
            const next = slides[at].querySelector('a.spotlight-details');
            if (next) next.focus({ preventScroll: true });
        });
        show(0);
        root.hidden = false;
        let turn = 0;
        start = () => {
            if (!turn) turn = setInterval(() => {
                if (!root.isConnected) return (clearInterval(turn), (turn = 0));
                if (!reduced.matches && !root.matches(':hover') && !root.contains(document.activeElement)) show(at + 1);
            }, (Number(settings.interval_seconds) || 8) * 1000);
        };
        start();
    }, (error) => console.error('spotlight', error));
}
