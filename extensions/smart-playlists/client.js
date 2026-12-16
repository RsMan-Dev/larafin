// Smart playlists, linked from the preferences: each list's rules, sort and limit; its playlist is refreshed on demand.
const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const button = (text, onClick) => {
    const b = Object.assign(tag('button', text, 'focusable'), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};
const select = (options, current, label, onChange) => {
    const s = tag('select', '', 'focusable w-full min-w-0');
    s.append(...options.map((o) => Object.assign(tag('option', label(o)), { value: o, selected: o === current })));
    s.onchange = (e) => onChange(e.target.value);
    return s;
};

const field = (text, ...controls) => {
    const label = tag('label', text, 'form-field');
    label.append(...controls);
    return label;
};

const FIELDS = {
    Name: 'text', OfficialRating: 'text', Album: 'text', Genres: 'list', Tags: 'list', Studios: 'list', Artists: 'list',
    ProductionYear: 'number', CommunityRating: 'number', PlayCount: 'number', RunTimeMinutes: 'number',
    IsPlayed: 'flag', IsFavorite: 'flag', DateCreated: 'date',
};
const OPS = {
    text: ['equals', 'not_equals', 'contains', 'not_contains'],
    list: ['equals', 'not_equals', 'contains', 'not_contains'],
    number: ['equals', 'not_equals', 'greater', 'less'],
    flag: ['equals'],
    date: ['within_days'],
};
const SORTABLE = Object.keys(FIELDS).filter((f) => ['text', 'number', 'date'].includes(FIELDS[f]));
const MEDIA = ['Movie', 'Series', 'Episode', 'Audio'];

export default async function (host) {
    host.slot('settings.links', (el) => {
        const link = Object.assign(tag('a', '', 'menu-item'), { href: '/web/extensions/smart-playlists/' });
        link.dataset.nav = '';
        const icon = tag('span', 'playlist_add_check', 'material-icons mr-4 text-muted');
        icon.setAttribute('aria-hidden', 'true');
        link.append(icon, host.t('title'));
        el.append(link);
        return () => link.remove();
    });
    function settings(view) {
        const el = tag('div', '', 'mx-auto max-w-6xl px-4 py-6 smart-playlists');
        view.append(el);
        el.append(tag('h1', host.t('title'), 'section-title'));
        const box = tag('section', '', 'mt-6');
        el.append(box);
        let open = true;
        const show = (...nodes) => {
            if (!open) return;
            box.textContent = '';
            box.append(...nodes);
        };
        const failed = () => show(tag('div', host.t('failed'), 'alert'));
        const request = (method, path, body) =>
            host.fetch(path, { method, headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
                .then((r) => (r.ok ? (r.status === 204 ? null : r.json()) : r.text().then((t) => Promise.reject(t))));

        function lists() {
            request('GET', '/lists').then((all) => {
                const note = tag('p', '', 'text-sm text-muted mt-3');
                const rows = tag('ul', '', 'surface grid divide-y divide-line');
                rows.append(...all.map((d) => row(d, note)));
                const add = tag('div', '', 'mb-4');
                add.append(button(host.t('new'), () => editor(null)));
                show(add, note, all.length ? rows : tag('p', host.t('empty'), 'empty'));
            }, failed);
        }

        const named = (el, key) => (el.setAttribute('aria-label', host.t(key)), el);
        function ask(text, onYes) {
            const d = tag('dialog');
            const no = button(host.t('cancel'), () => d.close());
            const yes = button(host.t('delete'), () => {
                d.close();
                onYes();
            });
            yes.classList.add('danger');
            const footer = tag('footer');
            footer.append(no, yes);
            d.setAttribute('aria-label', text);
            d.append(tag('p', text), footer);
            d.addEventListener('close', () => d.remove());
            document.body.append(d);
            d.showModal();
            no.focus();
        }

        function row(d, note) {
            const line = tag('li', '', 'flex flex-wrap items-center space-x-3 px-4 py-3');
            const del = button(host.t('delete'), () => ask(host.t('confirmDelete'), () => request('DELETE', `/lists/${d.id}`).then(lists, failed)));
            del.classList.add('danger');
            const actions = tag('div', '', 'flex shrink-0 space-x-2');
            actions.append(
                button(host.t('edit'), () => editor(d)),
                button(host.t('refresh'), () => request('POST', `/lists/${d.id}/refresh`).then((r) => (note.textContent = host.t('refreshed', r)), () => (note.textContent = host.t('failed')))),
                del,
            );
            line.append(tag('span', `${d.name} · ${host.t('media_' + d.media)}`, 'min-w-0 flex-1 truncate'), actions);
            return line;
        }

        function editor(def) {
            const draft = def ? JSON.parse(JSON.stringify(def)) : { id: '', name: '', media: 'Movie', rules: [], match: 'all', sort: { field: 'Name', order: 'asc' }, limit: null };
            const message = Object.assign(tag('div', '', 'alert'), { hidden: true });
            const rulesBox = tag('div', '', 'wide');
            const redraw = () => {
                rulesBox.textContent = '';
                rulesBox.append(...draft.rules.map((rule, i) => ruleRow(rule, i)), button(host.t('ruleAdd'), () => (draft.rules.push({ field: 'Name', op: 'equals', value: '' }), redraw())));
            };
            const ruleRow = (rule, i) => {
                const value = FIELDS[rule.field] === 'flag'
                    ? select(['true', 'false'], rule.value, (v) => host.t(v === 'true' ? 'yes' : 'no'), (v) => (rule.value = v))
                    : Object.assign(tag('input', '', 'focusable w-full min-w-0'), { type: FIELDS[rule.field] === 'number' ? 'number' : 'text', value: rule.value, oninput: (e) => (rule.value = e.target.value) });
                const line = tag('div', '', 'grid gap-2 md:grid-cols-4 mb-3');
                line.append(
                    named(select(Object.keys(FIELDS), rule.field, (f) => host.t('field_' + f), (f) => {
                        Object.assign(rule, { field: f, op: OPS[FIELDS[f]][0], value: FIELDS[f] === 'flag' ? 'true' : '' });
                        redraw();
                    }), 'ruleField'),
                    named(select(OPS[FIELDS[rule.field]], rule.op, (o) => host.t('op_' + o), (o) => (rule.op = o)), 'ruleOp'),
                    named(value, 'ruleValue'),
                    button(host.t('ruleRemove'), () => (draft.rules.splice(i, 1), redraw())),
                );
                return line;
            };
            const save = () => {
                const limit = draft.limit === null || draft.limit === '' ? null : Number(draft.limit);
                request('POST', '/lists', { ...draft, limit }).then(lists, (text) => Object.assign(message, { hidden: false, textContent: `${host.t('failed')} ${text}` }));
            };
            redraw();
            const actions = tag('div', '', 'form-actions');
            actions.append(button(host.t('save'), save), button(host.t('cancel'), lists));
            const form = tag('div', '', 'form-grid');
            form.append(
                field(host.t('name'), Object.assign(tag('input', '', 'focusable w-full min-w-0'), { type: 'text', value: draft.name, oninput: (e) => (draft.name = e.target.value) })),
                field(host.t('media'), select(MEDIA, draft.media, (m) => host.t('media_' + m), (m) => (draft.media = m))),
                tag('h2', host.t('rules'), 'form-section'),
                rulesBox,
                field(host.t('match'), select(['all', 'any'], draft.match, (m) => host.t('match_' + m), (m) => (draft.match = m))),
                field(host.t('sort'), select(SORTABLE, draft.sort.field, (f) => host.t('field_' + f), (f) => (draft.sort.field = f)), select(['asc', 'desc'], draft.sort.order, (o) => host.t(o), (o) => (draft.sort.order = o))),
                field(host.t('limit'), Object.assign(tag('input', '', 'focusable w-full min-w-0'), { type: 'number', min: 1, value: draft.limit == null ? '' : draft.limit, oninput: (e) => (draft.limit = e.target.value) })),
                message,
                actions,
            );
            show(form);
        }

        show(tag('p', host.t('loading'), 'text-muted'));
        lists();
        return () => {
            open = false;
        };
    }
    host.page(settings);
}
