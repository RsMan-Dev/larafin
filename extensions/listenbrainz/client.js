// ListenBrainz, linked from the preferences: the user pastes their user token, or unlinks it.
const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const button = (text, onClick) => {
    const b = Object.assign(tag('button', text, 'focusable'), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};

export default async function (host) {
    host.slot('settings.links', (el) => {
        const link = Object.assign(tag('a', '', 'menu-item'), { href: '/web/extensions/listenbrainz/' });
        link.dataset.nav = '';
        const icon = tag('span', 'graphic_eq', 'material-icons mr-4 text-muted');
        icon.setAttribute('aria-hidden', 'true');
        link.append(icon, host.t('title'));
        el.append(link);
        return () => link.remove();
    });
    function settings(view) {
        const el = tag('div', '', 'mx-auto max-w-6xl px-4 py-6');
        view.append(el);
        el.append(tag('h1', host.t('title'), 'section-title'));
        const box = tag('section', '', 'contents');
        el.append(box);
        let open = true;
        const show = (...nodes) => {
            box.textContent = '';
            box.append(...nodes);
        };
        const call = (method, path, body) =>
            host.fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) }).then((r) => (r.ok ? r.json() : Promise.reject(r.status)));
        const failed = (text) => show(tag('div', text, 'alert'));
        function linked(s) {
            show(tag('p', host.t('linked')), tag('strong', s.name), button(host.t('unlink'), unlink));
        }
        function unlinked(message) {
            const input = Object.assign(tag('input', '', 'focusable'), { type: 'password', placeholder: host.t('token'), autocomplete: 'off' });
            input.dataset.nav = '';
            const label = tag('label', host.t('token'), 'form-field');
            label.append(input);
            const actions = tag('div', '', 'form-actions');
            actions.append(button(host.t('link'), () => link(input.value.trim())));
            const grid = tag('div', '', 'form-grid');
            grid.append(tag('p', host.t('unlinked'), 'wide'), label, ...(message ? [tag('div', message, 'alert')] : []), actions);
            show(grid);
        }
        function link(token) {
            call('POST', '/link', { token }).then((s) => open && linked(s), (status) => open && unlinked(host.t(status === 400 ? 'invalid' : 'failed')));
        }
        function unlink() {
            call('POST', '/unlink').then(() => open && unlinked(), () => open && failed(host.t('failed')));
        }
        show(tag('p', host.t('loading')));
        call('GET', '/status').then((s) => open && (s.linked ? linked(s) : unlinked()), () => open && failed(host.t('failed')));
        return () => {
            open = false;
        };
    }
    host.page(settings);
}
