// Watchlist: movies and series to watch later, apart from the favorites: "Ma liste" and named lists, added from the item menu, and the "Mes listes" page of them.

const KINDS = ['Movie', 'Series', 'Season', 'Episode'];
const SORTS = ['added', 'title'];
const BATCH = 100;
const DEFAULT = 'default';
const FAVORITES = 'favorites';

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
    const named = (list) => list !== DEFAULT && list !== FAVORITES;

    host.slot('nav.links', (el) => {
        const link = navLink('/web/extensions/watchlist/', 'bookmark', t('title'));
        el.append(link);
        return () => link.remove();
    });

    // The menu's favorite entry becomes the lists', in its place.
    host.filter('item.menu', (commands, ctx) => {
        const item = ctx && ctx.item;
        if (!item || !KINDS.includes(item.Type)) return commands;
        const add = { id: 'watchlist.add', group: 'top', name: t('addToList'), icon: 'playlist_add', run: () => manage(item) };
        const at = Math.max(0, commands.findIndex((c) => c.id === 'favorite'));
        const rest = commands.filter((c) => c.id !== 'favorite');
        rest.splice(at, 0, add);
        return rest;
    });

    // One checkbox per list, favorites first; each change is saved at once. Resolves 'changed' when the favorites changed.
    function manage(item) {
        return new Promise((done) => {
            const was = !!(item.UserData && item.UserData.IsFavorite);
            const el = document.body.appendChild(document.createElement('div'));
            const rows = tag('div', 'wl-rows');
            const row = (text, on, toggle) => {
                const input = Object.assign(tag('input'), { type: 'checkbox', checked: on });
                input.dataset.nav = '';
                input.onchange = () => {
                    const want = input.checked;
                    toggle(want).then((r) => (r.ok ? undefined : Promise.reject(r.status))).catch(() => {
                        input.checked = !want;
                        host.toast(t('failed'), 'error');
                    });
                };
                const label = tag('label', 'check', text);
                label.prepend(input);
                rows.append(label);
                return input;
            };
            const addList = (l, on) => row(l.id === DEFAULT ? t('myList') : l.name, on, (want) => send(`/lists/${l.id}/${item.Id}`, want ? 'PUT' : 'DELETE'));
            const favorite = row(t('favorites'), was, (on) => host.api(`/UserFavoriteItems/${item.Id}`, { method: on ? 'POST' : 'DELETE' }));
            Promise.all([host.fetch('/lists').then(json), host.fetch(`/item/${item.Id}`).then(json)]).then(
                ([lists, ids]) => lists.forEach((l) => addList(l, ids.includes(l.id))),
                () => rows.append(tag('p', 'empty', t('failed'))),
            );

            const name = Object.assign(document.createElement('input'), { type: 'text', maxLength: 80 });
            name.dataset.nav = '';
            const field = tag('label', '', t('newList'));
            field.append(name);
            const create = Object.assign(tag('button', 'btn', t('create')), { type: 'button' });
            create.dataset.nav = '';
            create.onclick = () => {
                const title = name.value.trim();
                if (!title) return;
                send('/lists', 'POST', { name: title })
                    .then(json)
                    .then((l) => send(`/lists/${l.id}/${item.Id}`, 'PUT').then((r) => (r.ok ? addList(l, true) : Promise.reject(r.status))))
                    .then(() => (name.value = ''), () => host.toast(t('failed'), 'error'));
            };
            const form = tag('div', 'wl-create');
            form.append(field, create);
            const body = tag('div', '');
            body.append(rows, form);

            let closed = false;
            let undo = () => {};
            const close = () => {
                if (closed) return;
                closed = true;
                undo();
                el.remove();
                done(favorite.checked !== was ? 'changed' : 'none');
            };
            const footer = Object.assign(tag('button', 'btn', t('close')), { type: 'button', autofocus: true });
            footer.dataset.nav = '';
            footer.onclick = close;
            undo = host.mount(el, host.ui.Dialog, { label: t('addToList'), onClose: close, children: body, footer });
        });
    }

    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-5xl px-4 py-6');
        el.append(box);
        Promise.all([host.fetch('/lists').then(json), host.api('/Users/Me').then(json)]).then(
            ([lists, me]) => page(box, lists, me.Id),
            () => box.append(tag('h1', 'section-title', t('title')), tag('p', 'empty', t('failed'))),
        );
    });

    function page(box, lists, userId) {
        const picker = tag('select', 'mb-4');
        for (const [value, text] of [[FAVORITES, t('favorites')], ...lists.map((l) => [l.id, l.id === DEFAULT ? t('myList') : l.name])]) {
            picker.append(Object.assign(tag('option', '', text), { value }));
        }
        picker.value = DEFAULT;
        const note = Object.assign(tag('div', '', 'alert wl-note'), { hidden: true });
        const fail = () => Object.assign(note, { textContent: t('failed'), hidden: false });
        const current = () => lists.find((l) => l.id === picker.value);
        const rename = Object.assign(tag('button', 'btn', t('rename')), { type: 'button' });
        rename.dataset.nav = '';
        rename.onclick = () => {
            const list = current();
            const title = (window.prompt(t('renamePrompt'), list.name) || '').trim();
            if (!title) return;
            send(`/lists/${list.id}`, 'PATCH', { name: title }).then((r) => {
                if (!r.ok) throw r.status;
                list.name = title;
                picker.selectedOptions[0].textContent = title;
                note.hidden = true;
            }).catch(fail);
        };
        const drop = Object.assign(tag('button', 'btn', t('delete')), { type: 'button' });
        drop.dataset.nav = '';
        drop.onclick = () => {
            const list = current();
            if (!window.confirm(t('deleteConfirm'))) return;
            send(`/lists/${list.id}`, 'DELETE').then((r) => {
                if (!r.ok) throw r.status;
                lists.splice(lists.indexOf(list), 1);
                picker.selectedOptions[0].remove();
                picker.value = DEFAULT;
                load();
            }).catch(fail);
        };
        const actions = tag('div', 'mb-6');
        actions.append(rename, drop);
        const content = tag('div');
        picker.onchange = () => load();

        // The titles the library still has; the others are hidden, not removed: a missing answer is not a deletion.
        const library = (list) => {
            const ids = list.map((e) => e.id);
            const batches = [];
            for (let i = 0; i < ids.length; i += BATCH) batches.push(ids.slice(i, i + BATCH));
            return Promise.all(batches.map((b) => host.api(`/Users/${userId}/Items?Ids=${b.join(',')}&Fields=PrimaryImageAspectRatio,UserData,ProductionYear`).then(json).then((d) => d.Items))).then((parts) => {
                const found = new Map([].concat(...parts).map((i) => [i.Id, i]));
                return list.filter((e) => found.has(e.id)).map((e) => ({ entry: e, item: found.get(e.id) }));
            });
        };
        const titlesOf = (list) =>
            list === FAVORITES
                ? host.api(`/Users/${userId}/Items?Filters=IsFavorite&Recursive=true&IncludeItemTypes=Movie,Series,Season,Episode&Fields=PrimaryImageAspectRatio,ProductionYear`)
                      .then(json)
                      .then((d) => d.Items.map((item) => ({ entry: { id: item.Id, added: 0 }, item })))
                : host.fetch(`/lists/${list}`).then(json).then(library);
        const unlist = (list, id) => (list === FAVORITES ? host.api(`/UserFavoriteItems/${id}`, { method: 'DELETE' }) : send(`/lists/${list}/${id}`, 'DELETE'));

        const load = () => {
            const list = picker.value;
            actions.hidden = !named(list);
            note.hidden = true;
            content.textContent = '';
            titlesOf(list).then((titles) => show(list, titles), () => content.append(tag('p', 'empty', t('failed'))));
        };

        const show = (list, titles) => {
            const grid = tag('div', 'wl-grid');
            const sort = tag('select', 'mb-6');
            for (const s of SORTS) sort.append(Object.assign(tag('option', '', t(s === 'added' ? 'sortAdded' : 'sortTitle')), { value: s }));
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
                remove.onclick = () => unlist(list, entry.id).then((r) => (r.ok ? wrap.remove() : fail()), fail);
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
            content.append(label, sort, grid);
        };

        box.textContent = '';
        box.append(tag('h1', 'section-title', t('title')), picker, actions, note, content);
        load();
    }
}
