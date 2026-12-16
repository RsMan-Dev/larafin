// Custom tabs: links and Markdown pages in the navigation, and the administrators' list of them at /web/extensions/custom-tabs/.

const KINDS = ['link', 'page'];

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text == null ? {} : { textContent: text });
const isLink = (url) => /^https?:\/\//.test(url);
const navLink = (href, icon, label) => {
    const a = Object.assign(document.createElement('a'), { className: 'drawer-entry', href });
    a.dataset.nav = '';
    const i = Object.assign(document.createElement('span'), { className: 'material-icons mr-4 text-muted', textContent: icon });
    i.setAttribute('aria-hidden', 'true');
    a.append(i, Object.assign(document.createElement('span'), { className: 'truncate', textContent: label }));
    return a;
};

export default function (host) {
    const t = host.t;
    const send = (path, method, body) =>
        host.fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) });
    const button = (name, onclick, disabled) => {
        const b = Object.assign(tag('button', 'menu-item', t(name)), { type: 'button', disabled: !!disabled, onclick });
        b.dataset.nav = '';
        return b;
    };

    host.slot('admin.links', (el) => {
        const link = navLink('/web/extensions/custom-tabs/', 'tab', t('title'));
        el.append(link);
        return () => link.remove();
    });

    host.slot('nav.links', (el) => {
        let gone = false;
        const links = [];
        host.fetch('/tabs').then((r) => (r.ok ? r.json() : [])).then((list) => {
            if (gone) return;
            for (const tab of list) {
                const a = navLink('', 'tab', tab.title);
                if (tab.kind === 'link') {
                    if (!isLink(tab.url)) continue;
                    Object.assign(a, { href: tab.url, target: '_blank', rel: 'noopener noreferrer' });
                } else {
                    a.href = `/web/extensions/custom-tabs/${encodeURIComponent(tab.id)}`;
                }
                el.append(a);
                links.push(a);
            }
        }, () => undefined);
        return () => {
            gone = true;
            links.forEach((a) => a.remove());
        };
    });

    host.page((el, path) => {
        const box = tag('div', 'mx-auto max-w-5xl px-4 py-6');
        el.append(box);
        if (path) {
            host.fetch(`/tabs/${encodeURIComponent(path)}`).then((r) => (r.ok ? r.json() : Promise.reject(r.status))).then((tab) => {
                const body = tag('div');
                body.innerHTML = tab.html;
                box.append(tag('h1', 'section-title', tab.title), body);
            }, () => box.append(tag('p', 'empty', t('missing'))));
        } else {
            admin(box);
        }
    });

    function admin(box) {
        const show = (node) => {
            box.textContent = '';
            box.append(node);
        };
        const saved = (r) => (r.ok ? reload() : undefined);
        const move = (tabs, i, dir) => {
            const ids = tabs.map((tab) => tab.id);
            const j = i + dir;
            [ids[i], ids[j]] = [ids[j], ids[i]];
            send('/admin/order', 'POST', ids).then(saved);
        };

        const form = (tab, tabs, people) => {
            const edit = tab || { id: '', title: '', kind: 'link', url: '', markdown: '', users: [], order: tabs.length };
            const title = Object.assign(tag('input'), { value: edit.title });
            const kind = tag('select');
            for (const k of KINDS) kind.append(Object.assign(tag('option', '', t(k === 'link' ? 'kindLink' : 'kindPage')), { value: k }));
            kind.value = edit.kind;
            const url = Object.assign(tag('input'), { type: 'url', value: edit.url });
            const markdown = Object.assign(tag('textarea'), { value: edit.markdown });
            const boxes = people.map((p) => Object.assign(tag('input'), { type: 'checkbox', value: p.Id, checked: edit.users.includes(p.Id) }));
            const field = (name, control) => {
                const label = tag('label', 'form-field', t(name));
                label.append(control);
                return label;
            };
            const picks = tag('div', 'form-checks');
            picks.append(...people.map((p, i) => {
                const label = tag('label', 'check');
                label.append(boxes[i], p.Name);
                return label;
            }));
            const submit = () =>
                send('/admin/tabs', 'POST', {
                    id: edit.id,
                    title: title.value,
                    kind: kind.value,
                    url: url.value,
                    markdown: markdown.value,
                    order: edit.order,
                    users: people.filter((_, i) => boxes[i].checked).map((p) => p.Id),
                }).then(saved);
            const panel = tag('div', 'form-grid');
            const actions = tag('div', 'form-actions');
            actions.append(button('save', submit), button('cancel', reload));
            panel.append(
                field('name', title),
                field('kind', kind),
                field('url', url),
                field('markdown', markdown),
                tag('h2', 'form-section', t('users')),
                picks,
                tag('p', 'wide text-soft', t('usersHelp')),
                actions,
            );
            return panel;
        };

        // The first click asks for a second one: the label changes, and a click elsewhere or 4 s later brings it back.
        const removable = (tab) => {
            const b = button('remove', null);
            let timer = 0;
            const calm = () => {
                clearTimeout(timer);
                document.removeEventListener('pointerdown', outside, true);
                b.textContent = t('remove');
                b.onclick = ask;
            };
            const outside = (e) => e.target !== b && calm();
            const ask = () => {
                b.textContent = t('removeConfirm');
                b.onclick = () => (calm(), send(`/admin/tabs/${encodeURIComponent(tab.id)}`, 'DELETE').then(saved));
                timer = setTimeout(calm, 4000);
                document.addEventListener('pointerdown', outside, true);
            };
            b.onclick = ask;
            return b;
        };

        const list = (tabs, people) => {
            const root = tag('div');
            root.append(tag('h2', 'section-title', t('title')));
            if (!tabs.length) root.append(tag('p', 'empty', t('none')));
            tabs.forEach((tab, i) => {
                const audience = tab.users.length ? tab.users.map((id) => ((people.find((p) => p.Id === id) || {}).Name || id)).join(', ') : t('everyone');
                const row = tag('div');
                row.append(
                    tag('span', '', `${tab.title} · ${t(tab.kind === 'link' ? 'kindLink' : 'kindPage')} · ${audience}`),
                    button('up', () => move(tabs, i, -1), i === 0),
                    button('down', () => move(tabs, i, 1), i === tabs.length - 1),
                    button('edit', () => show(form(tab, tabs, people))),
                    removable(tab),
                );
                root.append(row);
            });
            const add = Object.assign(tag('button', 'focusable', t('add')), { type: 'button', onclick: () => show(form(null, tabs, people)) });
            add.dataset.nav = '';
            root.append(add);
            return root;
        };

        const get = (path) => host.fetch(path).catch(() => ({ ok: false, status: 0 }));
        const reload = () =>
            Promise.all([get('/admin/tabs'), host.api('/Users').then((r) => (r.ok ? r.json() : [])).catch(() => [])])
                .then(([r, people]) => {
                    if (r.status === 403) return show(tag('p', 'empty', t('forbidden')));
                    if (!r.ok) return show(tag('p', 'empty', t('failed')));
                    return r.json().then((tabs) => show(list(tabs, people)));
                })
                .catch(() => show(tag('p', 'empty', t('failed'))));
        reload();
    }
}
