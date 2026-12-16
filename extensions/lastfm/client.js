// Last.fm, linked from the preferences: the user links the account on Last.fm's page, unlinks it, or imports the tracks they loved.
const refill = (el, ...nodes) => {
    while (el.firstChild) el.removeChild(el.firstChild);
    nodes.forEach((n) => el.appendChild(n));
};

const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const button = (text, onClick) => {
    const b = Object.assign(tag('button', text, 'focusable'), { type: 'button', onclick: onClick });
    b.dataset.nav = '';
    return b;
};

export default async function (host) {
    // what the status of a refused call says: not set up (503), key refused (400), sign-in refused (403), else no answer
    const reason = (status) => host.t(status === 503 ? 'unset' : status === 400 ? 'keyRefused' : status === 403 ? 'signInRefused' : 'failed');
    host.slot('settings.links', (el) => {
        const link = Object.assign(tag('a', '', 'menu-item'), { href: '/web/extensions/lastfm/' });
        link.dataset.nav = '';
        const icon = tag('span', 'music_note', 'material-icons mr-4 text-muted');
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
        let timer;
        let tries = 0;
        const show = (...nodes) => {
            box.textContent = '';
            box.append(...nodes);
        };
        const failed = (status) => show(tag('div', reason(status), 'alert'));
        const call = (method, path, body) =>
            host.fetch(path, { method, headers: { 'Content-Type': 'application/json' }, body: body === undefined ? undefined : JSON.stringify(body) }).then((r) => (r.ok ? r.json() : Promise.reject(r.status)));
        function linked(s) {
            const loved = Object.assign(tag('input', '', 'focusable'), { type: 'checkbox', checked: s.import_loved, onchange: (e) => call('POST', '/options', { import_loved: e.target.checked }).catch(failed) });
            const option = tag('label', host.t('loved'), 'check');
            option.prepend(loved);
            const actions = tag('div', '', 'form-actions');
            actions.append(button(host.t('unlink'), unlink));
            const grid = tag('div', '', 'form-grid');
            grid.append(tag('p', host.t('linked'), 'wide'), tag('strong', s.name, 'wide'), option, actions);
            show(grid);
        }
        function unlinked() {
            show(tag('p', host.t('unlinked')), button(host.t('link'), link));
        }
        function unlink() {
            call('POST', '/unlink').then(unlinked, failed);
        }
        function link() {
            // the window opens on the click itself, so the browser does not block it
            const page = window.open('', '_blank');
            call('POST', '/link').then((d) => {
                if (page) page.location = d.url;
                const address = Object.assign(tag('a', host.t('open')), { href: d.url, target: '_blank', rel: 'noopener' });
                show(tag('p', host.t('approve')), address);
                tries = 0;
                poll();
            }, (status) => {
                if (page) page.close();
                failed(status);
            });
        }
        function poll() {
            timer = setTimeout(() => call('GET', '/status').then((s) => {
                if (!open) return;
                if (s.linked) linked(s);
                else if (++tries < 100) poll();
                else unlinked();
            }, failed), 3000);
        }
        show(tag('p', host.t('loading')));
        call('GET', '/status').then((s) => open && (s.linked ? linked(s) : unlinked()), failed);
        return () => {
            open = false;
            clearTimeout(timer);
        };
    }
    // Last.fm's return: the page takes the state and token from its address, asks larafin to finish the link, and drops them from the address.
    host.page((el, path) => {
        const sub = path.replace(/\/$/, '');
        if (sub === '') return settings(el);
        if (sub !== 'callback') return;
        const box = tag('div', '', 'mx-auto max-w-5xl px-4 py-6');
        refill(el, box);
        const params = new URLSearchParams(location.search);
        const state = params.get('state');
        const token = params.get('token');
        history.replaceState(null, '', location.pathname);
        if (!state || !token) return box.append(tag('p', host.t('failed')));
        host.fetch('/callback', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ state, token }) })
            .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
            .then((d) => refill(box, tag('p', `${host.t('linked')} ${d.name}`)), (status) => refill(box, tag('p', reason(status))));
    });
}
