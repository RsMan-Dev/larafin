// ListenBrainz in the preferences: the user pastes their user token, or unlinks it.
const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const button = (text, onClick) => {
    const b = Object.assign(tag('button', text, 'focusable'), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};

export default async function (host) {
    host.slot('settings.sections', (el) => {
        const box = tag('section', '', 'contents');
        el.append(box);
        let open = true;
        const show = (...nodes) => {
            box.textContent = '';
            box.append(...nodes);
        };
        const call = (method, path, body) =>
            host.fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) }).then((r) => (r.ok ? r.json() : Promise.reject(r.status)));
        const heading = () => tag('h2', host.t('title'));
        const failed = (text) => show(heading(), tag('div', text, 'alert'));
        function linked(s) {
            show(heading(), tag('p', host.t('linked')), tag('strong', s.name), button(host.t('unlink'), unlink));
        }
        function unlinked(message) {
            const input = Object.assign(tag('input', '', 'focusable'), { type: 'password', placeholder: host.t('token'), autocomplete: 'off' });
            input.dataset.nav = '';
            show(heading(), tag('p', host.t('unlinked')), input, button(host.t('link'), () => link(input.value.trim())), message ? tag('div', message, 'alert') : '');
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
    });
}
