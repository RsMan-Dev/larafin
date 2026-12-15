// Themes in the preferences: the user's palette on the page (else the admin's default), the admin's custom CSS after it.
const tag = (name, text, className) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
const SWATCH = ['--c-ink', '--c-panel', '--c-soft'];

export default async function (host) {
    const root = document.documentElement;
    const get = (path) => host.fetch(path).then((r) => (r.ok ? r : Promise.reject(r.status)));
    let themes, state, css;
    try {
        [themes, state, css] = await Promise.all([get('/themes').then((r) => r.json()), get('/me').then((r) => r.json()), get('/custom.css').then((r) => r.text())]);
    } catch (e) {
        return; // not signed in: the core's palette stays
    }
    const base = SWATCH.reduce((acc, key) => {
        acc[key] = getComputedStyle(root).getPropertyValue(key).trim();
        return acc;
    }, {});
    const keys = [...new Set([].concat(...themes.map((t) => t.vars.map(([key]) => key))))];
    const find = (id) => themes.find((t) => t.id === id) || themes[0];
    const colour = (theme, key) => {
        const hit = theme.vars.find(([k]) => k === key);
        return hit && hit[1] != null ? hit[1] : base[key];
    };
    const apply = (theme) => {
        for (const key of keys) root.style.removeProperty(key);
        for (const [key, value] of theme.vars) root.style.setProperty(key, value);
    };
    apply(find(state.theme));
    if (css) document.head.append(Object.assign(tag('style'), { id: 'themes-custom', textContent: css }));

    host.slot('settings.sections', (el) => {
        const box = tag('section', '', 'contents');
        el.append(box);
        const failed = () => box.append(tag('div', host.t('failed'), 'alert'));
        const choose = (value) => {
            const body = JSON.stringify({ theme: value });
            host.fetch('/me', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body }).then(async (r) => {
                if (!r.ok) return failed();
                state = await r.json();
                apply(find(state.theme));
                draw();
            }, failed);
        };
        const swatch = (theme) => {
            const dots = tag('span', '', 'swatches');
            for (const key of SWATCH) {
                const dot = tag('i');
                dot.style.background = `rgb(${colour(theme, key)})`;
                dots.append(dot);
            }
            return dots;
        };
        const option = (label, theme, pressed, value) => {
            const b = Object.assign(tag('button', '', 'focusable'), { type: 'button', onclick: () => choose(value) });
            b.dataset.nav = '';
            b.setAttribute('aria-pressed', String(pressed));
            b.append(swatch(theme), tag('span', label));
            return b;
        };
        const draw = () => {
            box.textContent = '';
            const followed = find(state.default);
            box.append(
                tag('h2', host.t('title')),
                option(host.t('follow', { name: host.t(`theme.${followed.id}`) }), followed, state.follows_admin, 'default'),
                ...themes.map((t) => option(host.t(`theme.${t.id}`), t, !state.follows_admin && t.id === state.theme, t.id)),
            );
        };
        draw();
    });
}
