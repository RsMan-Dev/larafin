// MDBList lists as collections, at /web/extensions/mdblist/: the lists, their editor and a sync button. Plain DOM.
const refill = (el, ...nodes) => {
    while (el.firstChild) el.removeChild(el.firstChild);
    nodes.forEach((n) => el.appendChild(n));
};

const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const button = (text, onClick) => {
    const b = Object.assign(tag('button', text, 'focusable'), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};

export default function (host) {
    const t = (key) => host.t(key);
    host.slot('admin.links', (el) => {
        const link = Object.assign(document.createElement('a'), { className: 'menu-item', href: '/web/extensions/mdblist/', textContent: t('title') });
        link.dataset.nav = '';
        el.append(link);
    });
    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-6xl px-4 py-6');
        const note = tag('p');
        const request = (method, path, body) =>
            host.fetch(path, { method, headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
                .then((r) => (r.ok ? (r.status === 204 ? null : r.json()) : r.text().then((m) => Promise.reject(m))));
        const failed = (m) => (note.textContent = typeof m === 'string' && m ? m : t('failed'));

        function list() {
            refill(box, tag('p', t('loading')));
            request('GET', '/lists').then((all) => {
                refill(box, 
                    tag('h1', 'section-title', t('title')),
                    tag('p', t('ownNote')),
                    button(t('new'), () => editor(null)),
                    button(t('syncNow'), () => request('POST', '/sync').then(() => { note.textContent = t('syncing'); list(); }, failed)),
                    note,
                    ...(all.length ? all.map(row) : [tag('p', t('empty'))]),
                );
            }, failed);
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
            const field = (key, label) => [
                tag('label', label),
                Object.assign(tag('input', '', 'focusable'), { type: 'text', value: draft[key], oninput: (e) => (draft[key] = e.target.value) }),
            ];
            refill(box, 
                tag('h1', 'section-title', t('title')),
                tag('p', t('sourceHelp')),
                ...field('source', t('source')),
                ...field('name', t('name')),
                button(t('save'), () => request('POST', '/lists', { id: draft.id, source: draft.source, name: draft.name }).then(list, failed)),
                button(t('cancel'), list),
                note,
            );
        }

        el.append(box);
        list();
    });
}
