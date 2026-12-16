// Watchlist: movies and series to watch later, apart from the favorites; a bookmark on each title, and the "My list" page of them.

const KINDS = ['Movie', 'Series', 'Season', 'Episode'];
const SORTS = ['added', 'title'];
const BATCH = 100;

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text == null ? {} : { textContent: text });
const navLink = (href, icon, label) => {
    const a = Object.assign(document.createElement('a'), { className: 'drawer-entry', href });
    a.dataset.nav = '';
    const i = Object.assign(document.createElement('span'), { className: 'material-icons mr-4 text-muted', textContent: icon });
    i.setAttribute('aria-hidden', 'true');
    a.append(i, Object.assign(document.createElement('span'), { className: 'truncate', textContent: label }));
    return a;
};

export default function (host) {
    const t = host.t;
    const send = (path, method, body) =>
        host.fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
    const json = (r) => (r.ok ? r.json() : Promise.reject(r.status));

    host.slot('nav.links', (el) => {
        const link = navLink('/web/extensions/watchlist/', 'bookmark', t('title'));
        el.append(link);
        return () => link.remove();
    });

    host.slot('item.actions', (el, item) => {
        if (!item || !KINDS.includes(item.Type)) return;
        let gone = false;
        let on = false;
        const button = Object.assign(tag('button', 'icon action'), { type: 'button' });
        button.dataset.nav = '';
        const note = Object.assign(tag('div', '', 'alert wl-note'), { hidden: true });
        const paint = (state) => {
            on = state;
            const label = t(on ? 'removeFromList' : 'addToList');
            Object.assign(button, { title: label });
            button.setAttribute('aria-label', label);
            button.setAttribute('aria-pressed', String(on));
            button.innerHTML = `<svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true"><path d="M6 3h12v18l-6-4-6 4z" fill="${on ? 'currentColor' : 'none'}" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/></svg>`;
        };
        paint(false);
        host.fetch(`/has/${item.Id}`).then(json).then((d) => !gone && paint(d.in), () => undefined);
        const fail = (text) => Object.assign(note, { textContent: text, hidden: false });
        button.onclick = () =>
            send(`/list/${item.Id}`, on ? 'DELETE' : 'PUT').then((r) => {
                note.hidden = true;
                if (r.ok) paint(!on);
                else fail(t(r.status === 409 ? 'full' : 'failed'));
            }, () => fail(t('failed')));
        el.append(button, note);
        return () => {
            gone = true;
            button.remove();
            note.remove();
        };
    });

    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-5xl px-4 py-6');
        el.append(box);
        box.append(tag('h1', 'section-title', t('title')));
        Promise.all([host.fetch('/list').then(json), host.api('/Users/Me').then(json)]).then(
            ([list, me]) => library(box, list, me.Id),
            () => box.append(tag('p', 'empty', t('failed'))),
        );
    });

    // The titles the library still has; the others are hidden, not removed: a missing answer is not a deletion. A failed lookup shows the failure.
    function library(box, list, userId) {
        const ids = list.map((e) => e.id);
        const batches = [];
        for (let i = 0; i < ids.length; i += BATCH) batches.push(ids.slice(i, i + BATCH));
        Promise.all(batches.map((b) => host.api(`/Users/${userId}/Items?Ids=${b.join(',')}&Fields=PrimaryImageAspectRatio,UserData,ProductionYear`).then(json).then((d) => d.Items)))
            .then((parts) => {
                const found = new Map([].concat(...parts).map((i) => [i.Id, i]));
                const titles = list.filter((e) => found.has(e.id)).map((e) => ({ entry: e, item: found.get(e.id) }));
                show(box, titles);
            }, () => box.append(tag('p', 'empty', t('failed'))));
    }

    function show(box, titles) {
        const grid = tag('div', 'wl-grid');
        const sort = tag('select', 'mb-6');
        for (const s of SORTS) sort.append(Object.assign(tag('option', '', t(s === 'added' ? 'sortAdded' : 'sortTitle')), { value: s }));
        const note = Object.assign(tag('div', '', 'alert wl-note'), { hidden: true });
        const fail = () => Object.assign(note, { textContent: t('failed'), hidden: false });
        const option = Object.assign(tag('input'), { type: 'checkbox' });
        option.onchange = () => send('/options', 'PUT', { remove_when_watched: option.checked }).then((r) => r.ok || fail(), fail);
        send('/options').then(json).then((o) => (option.checked = o.remove_when_watched), () => undefined);
        const label = tag('label', 'check mb-4', t('removeWatched'));
        label.prepend(option);
        const card = ({ entry, item }) => {
            const wrap = tag('div', 'wl-card');
            const link = Object.assign(tag('a'), { href: `/web/items/${item.Id}` });
            link.dataset.nav = '';
            const image = tag('img', 'wl-poster');
            image.alt = '';
            const primary = item.ImageTags && item.ImageTags.Primary;
            if (primary) image.src = host.url(`/Items/${item.Id}/Images/Primary?maxWidth=300&tag=${primary}`);
            link.append(image, tag('span', 'wl-title', item.Name + (item.ProductionYear ? ` (${item.ProductionYear})` : '')));
            const remove = Object.assign(tag('button', 'btn', t('removeCard')), { type: 'button' });
            remove.dataset.nav = '';
            remove.onclick = () => send(`/list/${entry.id}`, 'DELETE').then((r) => (r.ok ? wrap.remove() : fail()), fail);
            wrap.append(link, remove);
            return wrap;
        };
        const draw = () => {
            const by = sort.value === 'title' ? (a, b) => a.item.Name.localeCompare(b.item.Name) : (a, b) => b.entry.added - a.entry.added;
            grid.textContent = '';
            titles.slice().sort(by).forEach((x) => grid.append(card(x)));
            if (!titles.length) grid.append(tag('p', 'empty', t('empty')));
        };
        sort.value = 'added';
        sort.onchange = draw;
        draw();
        box.textContent = '';
        box.append(tag('h1', 'section-title', t('title')), note, label, sort, grid);
    }
}
