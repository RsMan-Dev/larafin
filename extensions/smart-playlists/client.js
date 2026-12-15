// Smart playlists in the preferences: each list's rules, sort and limit; its playlist is refreshed on demand.
const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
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
    host.slot('settings.sections', (el) => {
        const box = tag('section', '', 'contents');
        el.append(box);
        let open = true;
        const show = (...nodes) => {
            if (!open) return;
            box.textContent = '';
            box.append(...nodes);
        };
        const heading = () => tag('h2', host.t('title'));
        const failed = () => show(heading(), tag('div', host.t('failed'), 'alert'));
        const request = (method, path, body) =>
            host.fetch(path, { method, headers: body === undefined ? {} : { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) })
                .then((r) => (r.ok ? (r.status === 204 ? null : r.json()) : r.text().then((t) => Promise.reject(t))));

        function lists() {
            request('GET', '/lists').then((all) => {
                const note = tag('p');
                show(heading(), button(host.t('new'), () => editor(null)), note, ...(all.length ? all.map((d) => row(d, note)) : [tag('p', host.t('empty'))]));
            }, failed);
        }

        function row(d, note) {
            const line = tag('div', '', 'contents');
            line.append(
                tag('span', `${d.name} · ${host.t('media_' + d.media)}`),
                button(host.t('edit'), () => editor(d)),
                button(host.t('refresh'), () => request('POST', `/lists/${d.id}/refresh`).then((r) => (note.textContent = host.t('refreshed', r)), () => (note.textContent = host.t('failed')))),
                button(host.t('delete'), () => window.confirm(host.t('confirmDelete')) && request('DELETE', `/lists/${d.id}`).then(lists, failed)),
            );
            return line;
        }

        function editor(def) {
            const draft = def ? JSON.parse(JSON.stringify(def)) : { id: '', name: '', media: 'Movie', rules: [], match: 'all', sort: { field: 'Name', order: 'asc' }, limit: null };
            const message = tag('div', '', 'alert');
            const rulesBox = tag('div');
            const redraw = () => {
                rulesBox.textContent = '';
                rulesBox.append(...draft.rules.map((rule, i) => ruleRow(rule, i)), button(host.t('ruleAdd'), () => (draft.rules.push({ field: 'Name', op: 'equals', value: '' }), redraw())));
            };
            const ruleRow = (rule, i) => {
                const value = FIELDS[rule.field] === 'flag'
                    ? select(['true', 'false'], rule.value, (v) => host.t(v === 'true' ? 'yes' : 'no'), (v) => (rule.value = v))
                    : Object.assign(tag('input', '', 'focusable'), { type: FIELDS[rule.field] === 'number' ? 'number' : 'text', value: rule.value, oninput: (e) => (rule.value = e.target.value) });
                const line = tag('div', '', 'contents');
                line.append(
                    select(Object.keys(FIELDS), rule.field, (f) => host.t('field_' + f), (f) => {
                        Object.assign(rule, { field: f, op: OPS[FIELDS[f]][0], value: FIELDS[f] === 'flag' ? 'true' : '' });
                        redraw();
                    }),
                    select(OPS[FIELDS[rule.field]], rule.op, (o) => host.t('op_' + o), (o) => (rule.op = o)),
                    value,
                    button(host.t('ruleRemove'), () => (draft.rules.splice(i, 1), redraw())),
                );
                return line;
            };
            const save = () => {
                const limit = draft.limit === null || draft.limit === '' ? null : Number(draft.limit);
                request('POST', '/lists', { ...draft, limit }).then(lists, (text) => (message.textContent = `${host.t('failed')} ${text}`));
            };
            redraw();
            show(
                heading(),
                tag('p', host.t('name')),
                Object.assign(tag('input', '', 'focusable'), { type: 'text', value: draft.name, oninput: (e) => (draft.name = e.target.value) }),
                tag('p', host.t('media')),
                select(MEDIA, draft.media, (m) => host.t('media_' + m), (m) => (draft.media = m)),
                tag('p', host.t('rules')),
                rulesBox,
                tag('p', host.t('match')),
                select(['all', 'any'], draft.match, (m) => host.t('match_' + m), (m) => (draft.match = m)),
                tag('p', host.t('sort')),
                select(SORTABLE, draft.sort.field, (f) => host.t('field_' + f), (f) => (draft.sort.field = f)),
                select(['asc', 'desc'], draft.sort.order, (o) => host.t(o), (o) => (draft.sort.order = o)),
                tag('p', host.t('limit')),
                Object.assign(tag('input', '', 'focusable'), { type: 'number', min: 1, value: draft.limit == null ? '' : draft.limit, oninput: (e) => (draft.limit = e.target.value) }),
                message,
                button(host.t('save'), save),
                button(host.t('cancel'), lists),
            );
        }

        show(tag('p', host.t('loading')));
        lists();
        return () => {
            open = false;
        };
    });
}
