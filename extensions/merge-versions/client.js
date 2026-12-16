// The merge page for administrators, at /web/extensions/merge-versions/: the groups that would merge, a button to merge
// them (a background task), and one to split every item with several versions in the chosen libraries. Plain DOM.

const refill = (el, ...nodes) => {
    while (el.firstChild) el.removeChild(el.firstChild);
    nodes.forEach((n) => el.appendChild(n));
};

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text == null ? {} : { textContent: text });
const navLink = (href, icon, label) => {
    const a = Object.assign(document.createElement('a'), { className: 'drawer-entry', href });
    a.dataset.nav = '';
    const i = Object.assign(document.createElement('span'), { className: 'material-icons mr-4 text-muted', textContent: icon });
    i.setAttribute('aria-hidden', 'true');
    a.append(i, Object.assign(document.createElement('span'), { className: 'truncate', textContent: label }));
    return a;
};

const fileName = (path) => path.split(/[\\/]/).pop();

// A version is named by its file; the full path is cut with an ellipsis and kept in the tooltip.
const version = (i) => {
    const li = tag('li', 'py-1 text-sm');
    li.append(tag('span', 'block truncate', i.Path ? fileName(i.Path) : i.Name));
    if (i.Path) li.append(Object.assign(tag('span', 'block truncate text-muted', i.Path), { title: i.Path }));
    return li;
};

// "Title (year)" for a movie, "Series · S1:E2 · Title" for an episode; a missing part is left out.
const title = (i) => {
    if (!i.SeriesName) return [i.Name, i.ProductionYear && `(${i.ProductionYear})`].filter(Boolean).join(' ');
    const se = i.ParentIndexNumber != null && i.IndexNumber != null ? `S${i.ParentIndexNumber}:E${i.IndexNumber}` : '';
    return [i.SeriesName, se, i.Name].filter(Boolean).join(' · ');
};

// Without a title the provider key stays, as secondary text.
const group = (g) => {
    const li = tag('li', 'min-w-0 px-4 py-3');
    const name = title(g.items[0]);
    li.append(name ? tag('span', 'block truncate font-semibold', name) : tag('span', 'block truncate text-sm text-muted', g.key));
    const versions = tag('ul', 'mt-2 divide-y divide-line');
    versions.append(...g.items.map(version));
    li.append(versions);
    return li;
};

export default function (host) {
    host.slot('admin.links', (el) => {
        const link = navLink('/web/extensions/merge-versions/', 'merge_type', host.t('title'));
        el.append(link);
        return () => link.remove();
    });
    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-5xl px-4 py-6');
        const out = tag('div');
        const say = (node) => refill(out, node);
        const fail = () => say(tag('p', 'empty', host.t('failed')));
        const call = (path, init) => host.fetch(path, init).catch(() => ({ ok: false, status: 0 }));
        const button = (label, onclick) => Object.assign(tag('button', 'mb-3 mr-3', label), { onclick });
        const preview = () =>
            call('/preview').then(async (r) => {
                if (r.status === 403) return say(tag('p', 'empty', host.t('forbidden')));
                if (!r.ok) return fail();
                const groups = await r.json();
                if (!groups.length) return say(tag('p', 'empty', host.t('none')));
                const list = tag('ul', 'surface divide-y divide-line');
                list.append(...groups.map(group));
                say(list);
            });
        const merge = () => call('/merge', { method: 'POST' }).then((r) => say(tag('p', '', r.ok ? host.t('merging') : host.t('failed'))));
        const split = () =>
            window.confirm(host.t('confirmSplit')) &&
            call('/split-all', { method: 'POST' }).then(async (r) => say(r.ok ? tag('p', '', `${host.t('split')}: ${await r.json()}`) : tag('p', 'empty', host.t('failed'))));
        const row = tag('div', 'flex flex-wrap');
        row.append(button(host.t('preview'), preview), button(host.t('merge'), merge), button(host.t('splitAll'), split));
        box.append(tag('h1', 'section-title', host.t('title')), row, out);
        refill(el, box);
        preview();
    });
}
