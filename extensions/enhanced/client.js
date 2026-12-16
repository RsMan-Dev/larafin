// Keyboard shortcuts and a random title button, each switched on by the user on the Improvements page, linked from the preferences.
const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 1.75, 2, 2.5, 3, 3.5, 4]; // the speeds of the player's menu
const FRAME = 1 / 30; // seconds a paused frame step moves
const EDITABLE = 'input, textarea, select, [contenteditable]';
const SHORTCUTS = [['/', 'keySearch'], ['h', 'keyHome'], ['r', 'keyRandom'], ['?', 'keyHelp'], [', .', 'keyFrame'], ['[ ]', 'keySpeed']];

let app = null; // the host, given to the default export
let t = () => '';
let prefs = { shortcuts: false, random: false };
let video = null; // the player's video, while the player draws its controls
const drawn = new Set(); // refreshers of the random buttons

const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const typing = (e) => e.target instanceof Element && !!e.target.closest(EDITABLE);
const onPlayer = () => location.pathname.endsWith('/play');

function apply(next) {
    prefs = next;
    drawn.forEach((refresh) => refresh());
}

// The switch is set at once, so that a second switch sent before the answer keeps the first.
function save(key, on, input) {
    const before = prefs[key];
    apply(Object.assign({}, prefs, { [key]: on }));
    app.fetch('/prefs', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(prefs) })
        .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
        .then(apply, () => {
            apply(Object.assign({}, prefs, { [key]: before }));
            input.checked = before;
        });
}

function randomTitle() {
    app.fetch('/random?type=Any').then((r) => (r.ok ? r.json() : Promise.reject(r.status))).then((d) => app.visit(`/web/items/${d.Id}`), (status) => app.toast(t(status === 404 ? 'none' : 'failed'), 'error'));
}

function list() {
    const dl = tag('dl', '', 'enhanced-keys');
    for (const [key, name] of SHORTCUTS) {
        const dt = tag('dt');
        dt.append(tag('kbd', key));
        dl.append(dt, tag('dd', t(name)));
    }
    return dl;
}

function help() {
    const el = tag('div');
    document.body.append(el);
    const close = () => {
        undo();
        el.remove();
    };
    const undo = app.mount(el, app.ui.Dialog, { title: t('shortcuts'), onClose: close, children: list() });
}

// The page's own keys stay on the player, where `h` moves the subtitles.
function onKey(e) {
    if (e.defaultPrevented || !prefs.shortcuts || e.ctrlKey || e.altKey || e.metaKey || typing(e) || onPlayer() || document.querySelector('dialog[open]')) return;
    const action = { '/': () => app.visit('/web/search'), h: () => app.visit('/web'), r: prefs.random ? randomTitle : null, '?': help }[e.key];
    if (!action) return;
    e.preventDefault();
    action();
}

function frame(dir) {
    if (video.paused) video.currentTime = Math.min(Math.max(0, video.currentTime + dir * FRAME), video.duration || Infinity);
}

function speed(dir) {
    const rate = video.playbackRate;
    const ahead = SPEEDS.filter((s) => (dir > 0 ? s > rate : s < rate));
    video.playbackRate = dir > 0 ? ahead[0] || SPEEDS[SPEEDS.length - 1] : ahead[ahead.length - 1] || SPEEDS[0];
}

function onPlayerKey(e) {
    if (e.defaultPrevented || !prefs.shortcuts || !video || e.ctrlKey || e.altKey || e.metaKey || typing(e)) return;
    const action = { ',': () => frame(-1), '.': () => frame(1), '[': () => speed(-1), ']': () => speed(1) }[e.key];
    if (!action) return;
    e.preventDefault();
    action();
}

function navLink(el) {
    const button = tag('button', '', 'menu-item enhanced-random');
    button.type = 'button';
    button.dataset.nav = '';
    const icon = tag('span', 'shuffle', 'material-icons');
    icon.setAttribute('aria-hidden', 'true');
    button.append(icon, t('random'));
    button.addEventListener('click', randomTitle);
    const refresh = () => (button.hidden = !prefs.random);
    refresh();
    drawn.add(refresh);
    el.append(button);
    return () => {
        drawn.delete(refresh);
        button.remove();
    };
}

function settings(el) {
    const box = tag('section', '', 'form-grid enhanced-prefs');
    const checks = tag('div', '', 'form-checks');
    const inputs = [];
    const switches = [['shortcuts', 'shortcuts', 'shortcutsHelp'], ['random', 'randomSwitch', 'randomHelp']].map(([key, name, help]) => {
        const input = Object.assign(tag('input', '', 'focusable'), { type: 'checkbox', checked: prefs[key] });
        inputs.push([key, input]);
        input.dataset.nav = '';
        input.addEventListener('change', () => save(key, input.checked, input));
        const label = tag('label', '', 'check');
        label.append(input, t(name));
        const row = tag('div');
        row.append(label, tag('p', t(help), 'enhanced-help'));
        return row;
    });
    checks.append(...switches);
    box.append(checks);
    el.append(box);
    // The answer to the load may come after the page is drawn: the boxes follow the switches then.
    const refresh = () => inputs.forEach(([key, input]) => (input.checked = prefs[key]));
    refresh();
    drawn.add(refresh);
    return () => {
        drawn.delete(refresh);
        box.remove();
    };
}

export default function (host) {
    app = host;
    t = host.t;
    host.fetch('/prefs').then((r) => (r.ok ? r.json() : prefs)).then(apply, () => undefined);
    window.addEventListener('keydown', onKey);
    host.slot('nav.links', navLink);
    host.slot('settings.links', (el) => {
        const link = Object.assign(tag('a', '', 'menu-item'), { href: '/web/extensions/enhanced/' });
        link.dataset.nav = '';
        const icon = tag('span', 'tune', 'material-icons mr-4 text-muted');
        icon.setAttribute('aria-hidden', 'true');
        link.append(icon, t('title'));
        el.append(link);
        return () => link.remove();
    });
    host.page((view) => {
        const el = tag('div', '', 'mx-auto max-w-6xl px-4 py-6');
        view.append(el);
        el.append(tag('h1', t('title'), 'section-title'));
        return settings(el);
    });
    host.slot('player.controls', (el, ctx) => {
        video = ctx && ctx.video ? ctx.video() : null;
        window.addEventListener('keydown', onPlayerKey);
        return () => {
            window.removeEventListener('keydown', onPlayerKey);
            video = null;
        };
    });
}
