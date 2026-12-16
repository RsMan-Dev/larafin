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
const button = (text, onClick, className = '') => {
    const b = Object.assign(tag('button', text, `focusable ${className}`), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};
const iconButton = (icon, label, onClick) => {
    const b = button('', onClick, 'icon');
    b.setAttribute('aria-label', label);
    const i = tag('span', icon, 'material-icons');
    i.setAttribute('aria-hidden', 'true');
    b.append(i);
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
        const box = tag('div', '', 'mx-auto max-w-6xl px-4 py-6');
        const note = tag('p', '', 'wide');
        const say = (msg, className) => {
            note.className = `wide ${className}`;
            note.textContent = msg;
        };
        const request = (method, path, body) =>
            host.fetch(path, { method, headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
                .then((r) => (r.ok ? ([202, 204].includes(r.status) ? null : r.json()) : r.text().then((m) => Promise.reject(m))));
        const failed = (m, fallback = t('failed')) => say(typeof m === 'string' && m ? m : fallback, 'alert');

        function list() {
            refill(box, tag('p', t('loading'), 'text-muted'));
            request('GET', '/rules').then((all) => {
                const bar = tag('div', '', 'mb-4 flex flex-wrap items-center space-x-3');
                bar.append(
                    button(t('new'), () => editor(null), 'primary'),
                    button(t('syncNow'), () => request('POST', '/sync').then(() => say(t('synced'), 'text-sm text-accent'), (m) => failed(m, t('syncFailed')))),
                );
                const rules = tag('ul', '', 'surface grid divide-y divide-line');
                rules.append(...all.map(row));
                refill(box,
                    tag('h1', t('title'), 'section-title'),
                    tag('p', t('ownNote'), 'mb-4 text-sm text-muted'),
                    bar,
                    note,
                    all.length ? rules : tag('p', t('empty'), 'text-muted'),
                );
            }, failed);
        }

        function preview(rule, details) {
            request('GET', `/rules/${rule.id}/preview`).then((p) => {
                refill(details, tag('p', `${t('previewCount')}: ${p.count}`, 'mt-2 text-soft'), ...(p.names.length ? p.names.map((n) => tag('div', n, 'truncate text-muted')) : [tag('p', t('noMatch'), 'text-muted')]));
            }, (m) => refill(details, tag('div', typeof m === 'string' && m ? m : t('failed'), 'alert')));
        }

        function row(rule) {
            const details = tag('div', '', 'min-w-0 text-sm');
            const arrow = tag('span', 'chevron_right', 'material-icons text-muted');
            arrow.setAttribute('aria-hidden', 'true');
            const label = tag('span', '', 'flex items-center space-x-2');
            label.append(tag('span', rule.name, 'min-w-0 flex-1 truncate'), arrow);
            const name = button('', () => preview(rule, details), 'bare min-w-0 flex-1 text-left');
            name.append(label);
            const head = tag('div', '', 'flex items-center space-x-2');
            head.append(
                name,
                iconButton('edit', t('edit'), () => editor(rule)),
                iconButton('delete', t('delete'), () => window.confirm(t('confirmDelete')) && request('DELETE', `/rules/${rule.id}`).then(list, failed)),
            );
            const item = tag('li', '', 'grid gap-2 px-4 py-3');
            item.append(head, ...(rule.error ? [tag('div', rule.error, 'alert')] : []), details);
            return item;
        }

        function editor(rule) {
            say('', '');
            const draft = rule ? JSON.parse(JSON.stringify(rule)) : { id: '', name: '', match: 'all', kinds: ['Movie'], conditions: [] };
            const conditions = tag('div', '', 'wide');
            const conditionRow = (c) => {
                const value = Object.assign(tag('input', '', 'focusable'), { type: NUMBERS.includes(c.field) ? 'number' : 'text', value: c.value, oninput: (e) => (c.value = e.target.value) });
                const line = tag('div', '', 'condition');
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
            actions.append(button(t('save'), () => request('POST', '/rules', draft).then(list, failed), 'primary'), button(t('cancel'), list));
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
