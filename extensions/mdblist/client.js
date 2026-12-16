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
        const box = tag('div', '', 'mdblist mx-auto max-w-6xl px-4 py-6');
        const note = tag('p', '', 'wide');
        const say = (text, error) => Object.assign(note, { textContent: text, className: text ? `wide mt-3 ${error ? 'alert' : 'text-sm text-muted'}` : 'wide' });
        const request = (method, path, body) =>
            host.fetch(path, { method, headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
                .then((r) => (r.ok ? r.text().then((text) => (text ? JSON.parse(text) : null)) : r.text().then((m) => Promise.reject(m))));
        const reason = (m) => (typeof m === 'string' && m ? m : t('failed'));
        const failed = (m) => say(reason(m), true);

        function list() {
            refill(box, tag('p', t('loading'), 'text-muted'));
            request('GET', '/lists').then((all) => {
                const bar = tag('div', '', 'flex flex-wrap items-center space-x-3 mt-4');
                bar.append(button(t('new'), () => editor(null)), button(t('syncNow'), () => request('POST', '/sync').then(() => { say(t('syncing')); list(); }, failed)));
                const rows = tag('ul', '', 'surface grid divide-y divide-line mt-6');
                rows.append(...all.map(row));
                refill(box,
                    tag('h1', t('title'), 'section-title'),
                    tag('p', t('ownNote'), 'text-sm text-muted'),
                    bar,
                    note,
                    all.length ? rows : tag('p', t('empty'), 'empty'),
                );
            }, (m) => refill(box, tag('p', reason(m), 'alert')));
        }

        function row(item) {
            const line = tag('li', '', 'flex flex-wrap items-center space-x-3 px-4 py-3');
            const text = tag('div', '', 'min-w-0 flex-1');
            const del = button(t('delete'), () => window.confirm(t('confirmDelete')) && request('DELETE', `/lists/${item.id}`).then(list, failed));
            del.classList.add('danger');
            text.append(tag('span', `${item.name} (${item.source})`, 'block truncate'));
            if (item.error) text.append(tag('div', item.error, 'alert mt-2'));
            const actions = tag('div', '', 'flex shrink-0 space-x-2');
            actions.append(button(t('edit'), () => editor(item)), del);
            line.append(text, actions);
            return line;
        }

        function editor(item) {
            say('');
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
