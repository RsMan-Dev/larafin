// Simkl, linked from the preferences: the user links the account with the code shown here, or unlinks it.
const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const button = (text, onClick) => {
    const b = Object.assign(tag('button', text, 'focusable'), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};

export default async function (host) {
    // what the status of a refused call says: not set up (503), client ID refused (400), link refused (403), else no answer
    const reason = (status) => host.t(status === 503 ? 'unset' : status === 400 ? 'keyRefused' : status === 403 ? 'signInRefused' : 'failed');
    host.slot('settings.links', (el) => {
        const link = Object.assign(tag('a', '', 'menu-item'), { href: '/web/extensions/simkl/' });
        link.dataset.nav = '';
        const icon = tag('span', 'sync', 'material-icons mr-4 text-muted');
        icon.setAttribute('aria-hidden', 'true');
        link.append(icon, host.t('title'));
        el.append(link);
        return () => link.remove();
    });
    function settings(view) {
        const el = tag('div', '', 'mx-auto max-w-2xl px-4 py-6');
        view.append(el);
        el.append(tag('h1', host.t('title'), 'section-title'));
        const box = tag('section', '', 'contents');
        el.append(box);
        let open = true;
        let timer;
        const show = (...nodes) => {
            box.textContent = '';
            box.append(...nodes);
        };
        const failed = (status) => show(tag('div', reason(status), 'alert'));
        const call = (method, path) => host.fetch(path, { method }).then((r) => (r.ok ? r.json() : Promise.reject(r.status)));
        function linked() {
            show(tag('p', host.t('linked')), button(host.t('unlink'), unlink));
        }
        function unlinked() {
            show(tag('p', host.t('unlinked')), button(host.t('link'), link));
        }
        function unlink() {
            call('POST', '/unlink').then(unlinked, failed);
        }
        function link() {
            call('POST', '/link').then((d) => {
                const address = Object.assign(tag('a', d.verification_url), { href: d.verification_url, target: '_blank', rel: 'noopener' });
                show(tag('p', host.t('enter')), address, tag('strong', d.user_code), tag('p', host.t('waiting')));
                poll(Math.max(d.interval || 5, 1) * 1000);
            }, failed);
        }
        function poll(delay) {
            timer = setTimeout(() => call('POST', '/link/poll').then((d) => {
                if (!open) return;
                if (d.pending) poll(delay);
                else linked();
            }, (e) => {
                if (!open) return;
                if (e instanceof TypeError) poll(delay);
                else failed(e);
            }), delay);
        }
        show(tag('p', host.t('loading')));
        call('GET', '/status').then((s) => open && (s.linked ? linked() : unlinked()), failed);
        return () => {
            open = false;
            clearTimeout(timer);
        };
    }
    host.page(settings);
}
