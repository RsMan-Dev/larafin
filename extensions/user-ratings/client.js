// Personal ratings: half-star notes on a title with the server's average, and the page of the user's notes.

const KINDS = ['Movie', 'Series', 'Episode', 'MusicAlbum'];
const SORTS = ['rating', 'date'];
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

    // The server's average, shown, and a button opening the dialog where the user rates.
    host.slot('item.actions', (el, item) => {
        if (!item || !KINDS.includes(item.Type)) return;
        let gone = false;
        let mine = null;
        const row = tag('span', 'ur-stars');
        row.append(...stars(0));
        const average = tag('span', 'ur-average', t('noAverage'));
        const button = Object.assign(tag('button', 'btn ur-rate', t('rate')), { type: 'button' });
        button.dataset.nav = '';
        const show = (d) => {
            mine = d.mine;
            row.replaceChildren(...stars(d.average == null ? 0 : Math.round(d.average * 2)));
            row.setAttribute('aria-label', d.average == null ? t('noAverage') : t('valueText', { stars: num(d.average) }));
            average.textContent = d.average == null ? t('noAverage') : t('average', { value: num(d.average), count: d.count });
            button.textContent = mine ? t('mine', { stars: num(mine / 2) }) : t('rate');
        };
        const load = () => host.fetch(`/item/${item.Id}`).then(json).then((d) => !gone && show(d), () => undefined);
        button.onclick = () => dialog(item, mine).then((changed) => changed && load());
        el.append(row, average, button);
        load();
        return () => {
            gone = true;
            row.remove();
            average.remove();
            button.remove();
        };
    });

    // One button per half star; choosing one saves it and closes. Resolves true when the rating changed.
    function dialog(item, mine) {
        return new Promise((done) => {
            const el = document.body.appendChild(document.createElement('div'));
            const grid = tag('div', 'ur-choices');
            let closed = false;
            let undo = () => {};
            const close = (changed) => {
                if (closed) return;
                closed = true;
                undo();
                el.remove();
                done(changed === true);
            };
            const save = (method, body) =>
                send(`/item/${item.Id}`, method, body).then((r) => (r.ok ? close(true) : Promise.reject(r.status))).catch((status) => host.toast(t(status === 409 ? 'full' : 'failed'), 'error'));
            for (let value = 1; value <= 10; value++) {
                const choice = Object.assign(tag('button', 'btn ur-choice' + (value === mine ? ' ur-current' : '')), { type: 'button' });
                choice.dataset.nav = '';
                choice.setAttribute('aria-label', t('valueText', { stars: num(value / 2) }));
                if (value === mine) choice.setAttribute('aria-pressed', 'true');
                choice.append(tag('span', 'ur-stars', ''), tag('span', '', num(value / 2)));
                choice.firstChild.append(...stars(value));
                choice.onclick = () => (value === mine ? close() : save('PUT', { stars: value }));
                grid.append(choice);
            }
            const body = tag('div');
            body.append(grid);
            const footer = tag('div', 'ur-footer');
            if (mine) {
                const remove = Object.assign(tag('button', 'btn', t('remove')), { type: 'button' });
                remove.dataset.nav = '';
                remove.onclick = () => save('DELETE');
                footer.append(remove);
            }
            const shut = Object.assign(tag('button', 'btn', t('close')), { type: 'button' });
            shut.dataset.nav = '';
            shut.onclick = () => close();
            footer.append(shut);
            undo = host.mount(el, host.ui.Dialog, { title: t('label'), onClose: () => close(), children: body, footer });
            (grid.querySelector('.ur-current') || grid.children[5]).focus();
        });
    }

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
