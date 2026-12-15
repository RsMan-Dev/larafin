// Cinema mode for administrators, at /web/extensions/cinema-mode/: the trailers before a movie and the pre-roll folder. Plain DOM.

const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const json = (r) => (r.ok ? r.json() : Promise.reject(r.status));

export default function (host) {
    const t = host.t;

    host.slot('admin.links', (el) => {
        const link = Object.assign(tag('a', t('title'), 'menu-item'), { href: '/web/extensions/cinema-mode/' });
        link.dataset.nav = '';
        el.append(link);
        return () => link.remove();
    });

    host.page((el) => {
        const box = tag('div', '', 'mx-auto max-w-2xl px-4 py-6');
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
        const note = tag('p', '', 'mt-4');
        const number = Object.assign(tag('input', '', 'focusable'), { type: 'number', min: 0, max: 5, step: 1, value: saved.trailers });
        const unwatched = Object.assign(tag('input', '', 'focusable'), { type: 'checkbox', checked: saved.unwatched_only });
        const episodes = Object.assign(tag('input', '', 'focusable'), { type: 'checkbox', checked: saved.episodes });
        const choices = [].concat(sets.map((s) => [s.Id, s.Name]), folders.map((f) => [f.ItemId, f.Name]));
        if (saved.preroll_parent && !choices.some((c) => c[0] === saved.preroll_parent)) choices.push([saved.preroll_parent, saved.preroll_parent]);
        const select = tag('select', '', 'focusable');
        select.append(new Option(t('none'), ''), ...choices.map(([id, name]) => new Option(name, id)));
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

        box.append(
            tag('p', t('help'), 'text-soft'),
            row(t('trailers'), number),
            row(t('unwatchedOnly'), unwatched),
            row(t('episodes'), episodes),
            row(t('preroll'), select),
            tag('p', t('prerollHelp'), 'text-soft'),
            save,
            note,
        );
    }
}

function row(text, input) {
    const label = tag('label', '', 'form-field');
    label.append(tag('span', text), input);
    return label;
}
