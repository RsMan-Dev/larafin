// Cinema mode for administrators, at /web/extensions/cinema-mode/: the trailers before a movie and the pre-roll folder. Plain DOM.

const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const json = (r) => (r.ok ? r.json() : Promise.reject(r.status));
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

    host.slot('admin.links', (el) => {
        const link = navLink('/web/extensions/cinema-mode/', 'theaters', t('title'));
        el.append(link);
        return () => link.remove();
    });

    host.page((el) => {
        const box = tag('div', '', 'mx-auto max-w-6xl px-4 py-6');
        el.append(box);
        box.append(tag('h1', t('title'), 'section-title'));
        Promise.all([
            host.fetch('/settings').then(json),
            host.api('/Items?IncludeItemTypes=BoxSet&Recursive=true').then(json),
            host.api('/Library/VirtualFolders').then(json),
        ]).then(
            ([saved, sets, folders]) => form(box, saved, sets.Items || [], folders),
            () => box.append(tag('p', t('failed'), 'empty')),
        );
    });

    function form(box, saved, sets, folders) {
        const note = tag('p', '', 'wide');
        const number = Object.assign(tag('input', '', 'focusable'), { type: 'number', min: 0, max: 5, step: 1, value: saved.trailers });
        const unwatched = Object.assign(tag('input', '', 'focusable'), { type: 'checkbox', checked: saved.unwatched_only });
        const episodes = Object.assign(tag('input', '', 'focusable'), { type: 'checkbox', checked: saved.episodes });
        const groups = [
            [t('collections'), sets.map((s) => [s.Id, s.Name])],
            [t('libraries'), folders.map((f) => [f.ItemId, f.Name])],
        ];
        const select = tag('select', '', 'focusable');
        select.append(new Option(t('none'), ''), ...groups.filter(([, items]) => items.length).map(([label, items]) => optgroup(label, items)));
        if (saved.preroll_parent && !groups.some(([, items]) => items.some(([id]) => id === saved.preroll_parent))) select.append(new Option(saved.preroll_parent, saved.preroll_parent));
        select.value = saved.preroll_parent;

        const save = Object.assign(tag('button', t('save'), 'btn'), { type: 'button' });
        save.dataset.nav = '';
        save.onclick = () => {
            const body = {
                trailers: number.value === '' ? null : Number(number.value),
                unwatched_only: unwatched.checked,
                episodes: episodes.checked,
                preroll_parent: select.value,
            };
            host.fetch('/settings', { method: 'PUT', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) }).then(
                (r) => (note.textContent = r.ok ? t('saved') : t(r.status === 400 ? 'invalid' : 'failed')),
                () => (note.textContent = t('failed')),
            );
        };

        const checks = tag('div', '', 'form-checks cinema-checks');
        checks.append(check(unwatched, t('unwatchedOnly')), check(episodes, t('episodes')));
        const actions = tag('div', '', 'form-actions');
        actions.append(save);
        const grid = tag('div', '', 'form-grid');
        grid.append(field(t('trailers'), number), checks, field(t('preroll'), select, tag('small', t('prerollHelp'))), actions, note);
        box.append(tag('p', t('help'), 'text-soft'), grid);
    }
}

function optgroup(label, items) {
    const group = Object.assign(document.createElement('optgroup'), { label });
    group.append(...items.map(([id, name]) => new Option(name, id)));
    return group;
}

function field(text, ...controls) {
    const label = tag('label', text, 'form-field');
    label.append(...controls);
    return label;
}

function check(input, text) {
    const label = tag('label', '', 'check');
    label.append(input, text);
    return label;
}
