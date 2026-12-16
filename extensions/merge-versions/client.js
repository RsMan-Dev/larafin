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
        const button = (label, onclick) => Object.assign(tag('button', '', label), { onclick });
        const preview = () =>
            call('/preview').then(async (r) => {
                if (r.status === 403) return say(tag('p', 'empty', host.t('forbidden')));
                if (!r.ok) return fail();
                const groups = await r.json();
                if (!groups.length) return say(tag('p', 'empty', host.t('none')));
                const list = tag('div');
                for (const g of groups) {
                    list.append(tag('h3', '', g.key), ...g.items.map((i) => tag('p', '', `${i.Name} · ${i.Library} · ${i.Path || ''}`)));
                }
                say(list);
            });
        const merge = () => call('/merge', { method: 'POST' }).then((r) => say(tag('p', '', r.ok ? host.t('merging') : host.t('failed'))));
        const split = () =>
            window.confirm(host.t('confirmSplit')) &&
            call('/split-all', { method: 'POST' }).then(async (r) => say(r.ok ? tag('p', '', `${host.t('split')}: ${await r.json()}`) : tag('p', 'empty', host.t('failed'))));
        const row = tag('div');
        row.append(button(host.t('preview'), preview), button(host.t('merge'), merge), button(host.t('splitAll'), split));
        box.append(tag('h1', 'section-title', host.t('title')), row, out);
        refill(el, box);
        preview();
    });
}
