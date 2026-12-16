// MDBList lists as collections, at /web/extensions/mdblist/: the lists, their editor and a sync button. Plain DOM.
const refill = (el, ...nodes) => {
    while (el.firstChild) el.removeChild(el.firstChild);
    nodes.forEach((n) => el.appendChild(n));
};

const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const navLink = (href, icon, label) => {
    const a = Object.assign(document.createElement('a'), { className: 'drawer-entry', href });
    a.dataset.nav = '';
    const i = Object.assign(document.createElement('span'), { className: 'material-icons mr-4 text-muted', textContent: icon });
    i.setAttribute('aria-hidden', 'true');
    a.append(i, Object.assign(document.createElement('span'), { className: 'truncate', textContent: label }));
    return a;
};
const button = (text, onClick) => {
    const b = Object.assign(tag('button', text, 'focusable'), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};

export default function (host) {
    const t = (key) => host.t(key);
    host.slot('admin.links', (el) => {
        const link = navLink('/web/extensions/mdblist/', 'format_list_numbered', t('title'));
        el.append(link);
        return () => link.remove();
    });
    host.page((el) => {
        const box = tag('div', '', 'mx-auto max-w-6xl px-4 py-6');
        const note = tag('p', '', 'wide');
        const request = (method, path, body) =>
            host.fetch(path, { method, headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
                .then((r) => (r.ok ? r.text().then((text) => (text ? JSON.parse(text) : null)) : r.text().then((m) => Promise.reject(m))));
        const reason = (m) => (typeof m === 'string' && m ? m : t('failed'));
        const failed = (m) => (note.textContent = reason(m));

        function list() {
            refill(box, tag('p', t('loading')));
            request('GET', '/lists').then((all) => {
                refill(box, 
                    tag('h1', t('title'), 'section-title'),
                    tag('p', t('ownNote')),
                    button(t('new'), () => editor(null)),
                    button(t('syncNow'), () => request('POST', '/sync').then(() => { note.textContent = t('syncing'); list(); }, failed)),
                    note,
                    ...(all.length ? all.map(row) : [tag('p', t('empty'))]),
                );
            }, (m) => refill(box, tag('p', reason(m))));
        }

        function row(item) {
            const line = tag('div');
            line.append(
                tag('span', `${item.name} (${item.source})`),
                ...(item.error ? [tag('div', item.error, 'alert')] : []),
                button(t('edit'), () => editor(item)),
                button(t('delete'), () => window.confirm(t('confirmDelete')) && request('DELETE', `/lists/${item.id}`).then(list, failed)),
            );
            return line;
        }

        function editor(item) {
            note.textContent = '';
            const draft = item ? { ...item } : { id: '', source: '', name: '' };
            const field = (key, label, ...more) => {
                const el = tag('label', label, 'form-field');
                el.append(Object.assign(tag('input', '', 'focusable'), { type: 'text', value: draft[key], oninput: (e) => (draft[key] = e.target.value) }), ...more);
                return el;
            };
            const actions = tag('div', '', 'form-actions');
            actions.append(button(t('save'), () => request('POST', '/lists', { id: draft.id, source: draft.source, name: draft.name }).then(list, failed)), button(t('cancel'), list));
            const grid = tag('div', '', 'form-grid');
            grid.append(field('source', t('source'), tag('small', t('sourceHelp'))), field('name', t('name')), actions, note);
            refill(box, 
                tag('h1', t('title'), 'section-title'),
                grid,
            );
        }

        el.append(box);
        list();
    });
}
