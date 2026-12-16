// Automatic collections for administrators, at /web/extensions/auto-collections/: the rules, their editor, a preview and a sync button. Plain DOM.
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
const select = (options, current, label, onChange) => {
    const s = tag('select', '', 'focusable');
    s.append(...options.map((o) => Object.assign(tag('option', label(o)), { value: o, selected: o === current })));
    s.onchange = (e) => onChange(e.target.value);
    return s;
};

const field = (text, control) => {
    const label = tag('label', text, 'form-field');
    label.append(control);
    return label;
};

const FIELDS = ['Tag', 'Genre', 'Studio', 'Person', 'Title', 'Year', 'OfficialRating', 'CommunityRating'];
const OPS = {
    Tag: ['is', 'contains'], Genre: ['is', 'contains'], Studio: ['is', 'contains'], Person: ['is', 'contains'],
    Title: ['is', 'contains', 'regex'], Year: ['is', 'gt', 'lt'], OfficialRating: ['is'], CommunityRating: ['is', 'gt', 'lt'],
};
const NUMBERS = ['Year', 'CommunityRating'];
const KINDS = ['Movie', 'Series'];

export default function (host) {
    const t = (key) => host.t(key);
    host.slot('admin.links', (el) => {
        const link = navLink('/web/extensions/auto-collections/', 'auto_awesome_motion', t('title'));
        el.append(link);
        return () => link.remove();
    });
    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-6xl px-4 py-6');
        const note = tag('p', '', 'wide');
        const request = (method, path, body) =>
            host.fetch(path, { method, headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
                .then((r) => (r.ok ? (r.status === 204 ? null : r.json()) : r.text().then((m) => Promise.reject(m))));
        const failed = (m) => (note.textContent = typeof m === 'string' && m ? m : t('failed'));

        function list() {
            refill(box, tag('p', t('loading')));
            request('GET', '/rules').then((all) => {
                refill(box, 
                    tag('h1', t('title'), 'section-title'),
                    tag('p', t('ownNote')),
                    button(t('new'), () => editor(null)),
                    button(t('syncNow'), () => request('POST', '/sync').then(() => (note.textContent = t('synced')), failed)),
                    note,
                    ...(all.length ? all.map(row) : [tag('p', t('empty'))]),
                );
            }, failed);
        }

        function row(rule) {
            const details = tag('div');
            const line = tag('div', '', 'contents');
            line.append(
                tag('span', rule.name),
                ...(rule.error ? [tag('div', rule.error, 'alert')] : []),
                button(t('preview'), () => request('GET', `/rules/${rule.id}/preview`).then((p) => {
                    refill(details, tag('p', `${t('previewCount')}: ${p.count}`), ...(p.names.length ? p.names.map((n) => tag('div', n)) : [tag('p', t('noMatch'))]));
                }, (m) => refill(details, tag('div', typeof m === 'string' && m ? m : t('failed'), 'alert')))),
                button(t('edit'), () => editor(rule)),
                button(t('delete'), () => window.confirm(t('confirmDelete')) && request('DELETE', `/rules/${rule.id}`).then(list, failed)),
            );
            const wrap = tag('div');
            wrap.append(line, details);
            return wrap;
        }

        function editor(rule) {
            note.textContent = '';
            const draft = rule ? JSON.parse(JSON.stringify(rule)) : { id: '', name: '', match: 'all', kinds: ['Movie'], conditions: [] };
            const conditions = tag('div', '', 'wide');
            const conditionRow = (c) => {
                const value = Object.assign(tag('input', '', 'focusable'), { type: NUMBERS.includes(c.field) ? 'number' : 'text', value: c.value, oninput: (e) => (c.value = e.target.value) });
                const line = tag('div', '', 'contents');
                line.append(
                    select(FIELDS, c.field, (f) => t('field_' + f), (f) => Object.assign(c, { field: f, op: OPS[f][0], value: '' }) && redraw()),
                    select(OPS[c.field], c.op, (o) => t('op_' + o), (o) => (c.op = o)),
                    value,
                    button(t('conditionRemove'), () => (draft.conditions.splice(draft.conditions.indexOf(c), 1), redraw())),
                );
                return line;
            };
            const redraw = () => refill(conditions, ...draft.conditions.map(conditionRow), button(t('conditionAdd'), () => (draft.conditions.push({ field: 'Title', op: 'is', value: '' }), redraw())));
            const name = Object.assign(tag('input', '', 'focusable'), { type: 'text', value: draft.name, oninput: (e) => (draft.name = e.target.value) });
            const kinds = tag('div', '', 'form-checks');
            kinds.append(...KINDS.map((k) => {
                const check = Object.assign(tag('input', '', 'focusable'), {
                    type: 'checkbox',
                    checked: draft.kinds.includes(k),
                    onchange: (e) => (draft.kinds = e.target.checked ? [...draft.kinds, k] : draft.kinds.filter((x) => x !== k)),
                });
                const label = tag('label', t('kind_' + k), 'check');
                label.prepend(check);
                return label;
            }));
            const matching = select(['all', 'any'], draft.match, (m) => t(m === 'all' ? 'matchAll' : 'matchAny'), (m) => (draft.match = m));
            redraw();
            const grid = tag('div', '', 'form-grid');
            const actions = tag('div', '', 'form-actions');
            actions.append(button(t('save'), () => request('POST', '/rules', draft).then(list, failed)), button(t('cancel'), list));
            grid.append(
                field(t('name'), name),
                field(t('match'), matching),
                tag('h2', t('kinds'), 'form-section'),
                kinds,
                tag('h2', t('conditions'), 'form-section'),
                conditions,
                actions,
                note,
            );
            refill(box, 
                tag('h1', t('title'), 'section-title'),
                grid,
            );
        }

        el.append(box);
        list();
    });
}
