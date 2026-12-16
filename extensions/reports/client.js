// The reports for administrators, at /web/extensions/reports/: the library as a table filtered by type, library and missing
// field, sorted and paged here, with the CSV of the library and of the activity log. Plain DOM.

const refill = (el, ...nodes) => {
    while (el.firstChild) el.removeChild(el.firstChild);
    nodes.forEach((n) => el.appendChild(n));
};

const TYPES = ['Movie', 'Series', 'Episode', 'Audio', 'MusicAlbum'];
const MISSING = ['Overview', 'Image', 'ProviderIds', 'Subtitles'];
const COLUMNS = ['Name', 'Year', 'Type', 'Library', 'Path', 'Container', 'VideoCodec', 'Resolution', 'AudioCodec', 'Size', 'RunTime', 'DateAdded', 'ProviderIds'];
const SORTABLE = ['Name', 'Year', 'RunTime', 'DateAdded'];
const DAYS = [7, 30, 90, 365];
const PAGE = 100;

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text == null ? {} : { textContent: text });
const navLink = (href, icon, label) => {
    const a = Object.assign(document.createElement('a'), { className: 'drawer-entry', href });
    a.dataset.nav = '';
    const i = Object.assign(document.createElement('span'), { className: 'material-icons mr-4 text-muted', textContent: icon });
    i.setAttribute('aria-hidden', 'true');
    a.append(i, Object.assign(document.createElement('span'), { className: 'truncate', textContent: label }));
    return a;
};

const button = (label, onclick) => Object.assign(tag('button', '', label), { onclick });

const shown = (value) => {
    if (value == null) return '';
    if (typeof value === 'object') return Object.entries(value).map(([k, v]) => `${k}=${v}`).join(';');
    return String(value);
};

function select(options, value, onchange, name) {
    const sel = tag('select');
    sel.setAttribute('aria-label', name);
    for (const [v, label] of options) {
        sel.append(Object.assign(tag('option', '', label), { value: String(v), selected: String(v) === String(value) }));
    }
    sel.onchange = () => onchange(sel.value);
    const lab = tag('label', 'form-field', name);
    lab.append(sel);
    return lab;
}

export default function (host) {
    const t = (key) => host.t(key);
    host.slot('admin.links', (el) => {
        const link = navLink('/web/extensions/reports/', 'assessment', t('title'));
        el.append(link);
        return () => link.remove();
    });
    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-6xl px-4 py-6');
        const status = tag('p', 'text-muted', t('loading'));
        const table = tag('div', 'report-table');
        table.tabIndex = 0;
        const pager = tag('div');
        refill(el, box);
        refill(box, status);
        const state = { type: '', library: '', missing: '', days: 30, sort: 'Name', desc: false, page: 0, total: 0 };
        const query = () => `type=${state.type}&parent=${state.library}&missing=${state.missing}`;
        const save = async (path, name) => {
            const r = await host.fetch(path).catch(() => null);
            if (!r || !r.ok) return (status.textContent = t('failed'));
            const url = URL.createObjectURL(await r.blob());
            Object.assign(tag('a'), { href: url, download: name }).click();
            setTimeout(() => URL.revokeObjectURL(url), 1000);
        };
        const draw = (rows) => {
            const pages = Math.max(1, Math.ceil(state.total / PAGE));
            const head = tag('tr');
            for (const c of COLUMNS) {
                const th = tag('th');
                if (!SORTABLE.includes(c)) {
                    th.textContent = t(`col${c}`);
                } else {
                    const sorted = c === state.sort;
                    const sort = button(t(`col${c}`) + (sorted ? (state.desc ? ' ▼' : ' ▲') : ''), () => {
                        state.desc = sorted && !state.desc;
                        state.sort = c;
                        state.page = 0;
                        reload();
                    });
                    sort.className = 'bare';
                    if (sorted) th.setAttribute('aria-sort', state.desc ? 'descending' : 'ascending');
                    th.append(sort);
                }
                head.append(th);
            }
            const grid = tag('table');
            grid.append(head, ...rows.map((r) => {
                const tr = tag('tr');
                tr.append(...COLUMNS.map((c) => tag('td', '', c === 'Type' && TYPES.includes(r[c]) ? t(`kind${r[c]}`) : shown(r[c]))));
                return tr;
            }));
            refill(table, grid);
            const go = (page) => { state.page = page; reload(); };
            refill(pager, 
                Object.assign(button(t('previous'), () => go(state.page - 1)), { disabled: state.page === 0 }),
                tag('span', '', `${state.page + 1} / ${pages}`),
                Object.assign(button(t('next'), () => go(state.page + 1)), { disabled: state.page >= pages - 1 }),
            );
            status.textContent = `${t('count')}: ${state.total}`;
        };
        const reload = async () => {
            const order = state.desc ? 'desc' : 'asc';
            const r = await host.fetch(`/items?${query()}&sort=${state.sort}&order=${order}&page=${state.page + 1}&limit=${PAGE}`).catch(() => null);
            if (r && r.status === 403) return (status.textContent = t('forbidden'));
            if (!r || !r.ok) return (status.textContent = t('failed'));
            const data = await r.json();
            state.total = data.TotalRecordCount;
            draw(data.Items);
        };
        const reset = (key, value) => {
            state[key] = value;
            state.page = 0;
            reload();
        };
        const folders = host.api('/Library/VirtualFolders').then((r) => (r.ok ? r.json() : [])).catch(() => []);
        folders.then((list) => {
            const controls = tag('div', 'flex flex-wrap items-end');
            controls.append(
                select([['', t('allTypes')], ...TYPES.map((k) => [k, t(`kind${k}`)])], '', (v) => reset('type', v), t('filterType')),
                select([['', t('allLibraries')], ...list.map((f) => [f.ItemId, f.Name])], '', (v) => reset('library', v), t('filterLibrary')),
                select([['', t('missingNone')], ...MISSING.map((m) => [m, t(`missing${m}`)])], '', (v) => reset('missing', v), t('filterMissing')),
                button(t('exportCsv'), () => save(`/items.csv?${query()}&sort=${state.sort}&order=${state.desc ? 'desc' : 'asc'}`, 'items.csv')),
                select(DAYS.map((d) => [d, d]), state.days, (v) => { state.days = Number(v); }, t('periodDays')),
                button(t('activityCsv'), () => save(`/activity.csv?days=${state.days}`, 'activity.csv')),
            );
            for (const c of controls.children) c.style.margin = '0 0.5rem 0.5rem 0';
            refill(box, tag('h1', 'section-title', t('title')), controls, status, table, pager);
            reload();
        });
    });
}
