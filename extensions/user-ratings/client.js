// Personal ratings: half-star notes on a title with the server's average, and the page of the user's notes.

const KINDS = ['Movie', 'Series', 'Episode', 'MusicAlbum'];
const SORTS = ['rating', 'date'];
const BATCH = 100;
const STEPS = { ArrowRight: 1, ArrowLeft: -1 };
const CANCEL = ['Escape', 'Backspace', 'GoBack', 'BrowserBack'];

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text == null ? {} : { textContent: text });
const navLink = (href, icon, label) => {
    const a = Object.assign(document.createElement('a'), { className: 'drawer-entry', href });
    a.dataset.nav = '';
    const i = Object.assign(document.createElement('span'), { className: 'material-icons mr-4 text-muted', textContent: icon });
    i.setAttribute('aria-hidden', 'true');
    a.append(i, Object.assign(document.createElement('span'), { className: 'truncate', textContent: label }));
    return a;
};
const num = (v) => v.toLocaleString(undefined, { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const starClass = (value, i) => 'ur-star' + (value >= 2 * i + 2 ? ' ur-on' : value === 2 * i + 1 ? ' ur-half' : '');
const stars = (value) => [0, 1, 2, 3, 4].map((i) => tag('span', starClass(value, i), '★'));

export default function (host) {
    const t = host.t;
    const send = (path, method, body) =>
        host.fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
    const json = (r) => (r.ok ? r.json() : Promise.reject(r.status));

    host.slot('nav.links', (el) => {
        const link = navLink('/web/extensions/user-ratings/', 'star', t('title'));
        el.append(link);
        return () => link.remove();
    });

    host.slot('item.actions', (el, item) => {
        if (!item || !KINDS.includes(item.Type)) return;
        let gone = false;
        let mine = null;
        let editing = false;
        let draft = 0;
        const spans = stars(0);
        const row = tag('span', 'ur-row');
        const average = tag('span', 'ur-average');
        const note = Object.assign(tag('div', '', 'alert ur-note'), { hidden: true });
        const fail = (status) => {
            draw(mine);
            Object.assign(note, { textContent: t(status === 409 ? 'full' : 'failed'), hidden: false });
        };
        row.setAttribute('role', 'slider');
        row.setAttribute('aria-valuemin', '1');
        row.setAttribute('aria-valuemax', '10');
        row.setAttribute('aria-label', t('label'));
        row.title = t('rateHint');
        row.tabIndex = 0;
        row.dataset.nav = '';
        row.append(...spans);

        const draw = (value) => {
            spans.forEach((s, i) => (s.className = starClass(value || 0, i)));
            row.setAttribute('aria-valuetext', value ? t('valueText', { stars: num(value / 2) }) : t('unrated'));
            if (value) row.setAttribute('aria-valuenow', value);
            else row.removeAttribute('aria-valuenow');
        };
        const paint = (value) => {
            mine = value;
            draw(value);
        };
        const show = (d) => {
            paint(d.mine);
            average.textContent = d.average == null ? t('noAverage') : t('average', { value: num(d.average), count: d.count });
        };
        const load = () => host.fetch(`/item/${item.Id}`).then(json).then((d) => !gone && show(d), () => undefined);
        // Rating the current value again clears it.
        const rate = (value) => {
            const same = value === mine;
            editing = false;
            row.classList.remove('ur-editing');
            send(`/item/${item.Id}`, same ? 'DELETE' : 'PUT', same ? undefined : { stars: value }).then((r) => {
                note.hidden = true;
                if (r.ok) load();
                else fail(r.status);
            }, () => fail());
        };
        const start = () => {
            if (editing) return;
            editing = true;
            row.classList.add('ur-editing');
            draft = mine || 6;
            draw(draft);
        };
        const cancel = () => {
            if (!editing) return;
            editing = false;
            row.classList.remove('ur-editing');
            draw(mine);
        };

        spans.forEach((s, i) => {
            s.onclick = (e) => {
                if (!e.detail) return;
                const box = s.getBoundingClientRect();
                rate(2 * i + (e.clientX - box.left < box.width / 2 ? 1 : 2));
            };
        });
        // A click without a mouse (Enter on the focused row) edits instead of rating.
        row.onclick = (e) => {
            if (!e.detail) start();
        };
        row.onblur = cancel;
        row.onkeydown = (e) => {
            if (e.key === 'Delete') {
                if (mine) rate(mine);
                return;
            }
            if (!editing) {
                if (e.key !== 'Enter') return;
                e.preventDefault();
                return start();
            }
            // Confirming the saved value keeps it: only Delete or a click on it clears a rating.
            if (e.key === 'Enter') draft === mine ? cancel() : rate(draft);
            else if (CANCEL.includes(e.key)) cancel();
            else if (STEPS[e.key]) {
                draft = Math.min(10, Math.max(1, draft + STEPS[e.key]));
                draw(draft);
            }
            else return;
            e.preventDefault();
            e.stopPropagation();
        };

        el.append(row, average, note);
        paint(null);
        load();
        return () => {
            gone = true;
            row.remove();
            average.remove();
            note.remove();
        };
    });

    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-5xl px-4 py-6');
        el.append(box);
        box.append(tag('h1', 'section-title', t('title')));
        Promise.all([host.fetch('/mine').then(json), host.api('/Users/Me').then(json)]).then(
            ([list, me]) => library(box, list, me.Id),
            () => box.append(tag('p', 'empty', t('failed'))),
        );
    });

    // The rated titles the library still has; the others are hidden, not removed: a missing answer is not a deletion. A failed lookup shows the failure.
    function library(box, list, userId) {
        const batches = [];
        for (let i = 0; i < list.length; i += BATCH) batches.push(list.slice(i, i + BATCH).map((e) => e.id));
        Promise.all(batches.map((ids) => host.api(`/Users/${userId}/Items?Ids=${ids.join(',')}&Fields=PrimaryImageAspectRatio,ProductionYear`).then(json).then((d) => d.Items)))
            .then((parts) => {
                const found = new Map([].concat(...parts).map((i) => [i.Id, i]));
                show(box, list.filter((e) => found.has(e.id)).map((entry) => ({ entry, item: found.get(entry.id) })));
            }, () => box.append(tag('p', 'empty', t('failed'))));
    }

    function show(box, rated) {
        const grid = tag('div', 'ur-grid');
        const sort = tag('select', 'mb-6');
        for (const s of SORTS) sort.append(Object.assign(tag('option', '', t(s === 'rating' ? 'sortRating' : 'sortDate')), { value: s }));
        const card = ({ entry, item }) => {
            const wrap = tag('div', 'ur-card');
            const link = Object.assign(tag('a'), { href: `/web/items/${item.Id}` });
            link.dataset.nav = '';
            const image = tag('img', 'ur-poster');
            image.alt = '';
            const primary = item.ImageTags && item.ImageTags.Primary;
            if (primary) image.src = host.url(`/Items/${item.Id}/Images/Primary?maxWidth=300&tag=${primary}`);
            const row = tag('span', 'ur-stars');
            row.append(...stars(entry.stars));
            link.append(image, tag('span', 'ur-title', item.Name + (item.ProductionYear ? ` (${item.ProductionYear})` : '')), row);
            wrap.append(link);
            return wrap;
        };
        const draw = () => {
            const by = sort.value === 'rating' ? (a, b) => b.entry.stars - a.entry.stars || b.entry.at - a.entry.at : (a, b) => b.entry.at - a.entry.at;
            grid.textContent = '';
            rated.slice().sort(by).forEach((x) => grid.append(card(x)));
            if (!rated.length) grid.append(tag('p', 'empty', t('empty')));
        };
        sort.value = 'date';
        sort.onchange = draw;
        sort.hidden = !rated.length;
        draw();
        box.textContent = '';
        box.append(tag('h1', 'section-title', t('title')), sort, grid);
    }
}
