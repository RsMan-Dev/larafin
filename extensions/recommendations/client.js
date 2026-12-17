// Orders the home: the pinned sections first (my media, the way to everything, then what is in progress), then the server's plan of the day, where the libraries' own
// shelves sit among the recommendations; "Voir plus" (or reaching the end) brings the next page.

/** Library items by id, one request for all the shelves of a page; a failure is no items. */
const items = (host, ids) =>
    !ids.length
        ? Promise.resolve(new Map())
        : host
              .api(`/Items?ids=${ids.join(',')}&enableUserData=true&fields=PrimaryImageAspectRatio,ProductionYear&imageTypeLimit=1`)
              .then((r) => (r.ok ? r.json() : { Items: [] }))
              .then(({ Items }) => new Map(Items.map((i) => [i.Id, i])))
              .catch(() => new Map());

// Offline or refused: the answer is "not ok", never an unhandled rejection.
const post = (host, path, body) =>
    host.fetch(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: body && JSON.stringify(body) }).catch(() => ({ ok: false }));

const GENERIC = ['trending', 'popular', 'top'];
/** A shelf's title: its own text, or its translation, with the sources named by their translations. */
const titleOf = (host, title) => {
    if (typeof title === 'string') return title;
    const { key, params } = title;
    if (!params.sources) return host.t(key, params);
    return host.t(key, { ...params, sources: params.sources.map((n) => (GENERIC.includes(n) ? host.t(`source.${n}`) : n)).join(' · ') });
};

function more(host, next) {
    const button = Object.assign(document.createElement('button'), { type: 'button', className: 'btn mx-auto my-6 block', textContent: host.t('more') });
    button.dataset.nav = '';
    button.onclick = next;
    // The first report is the button's place on the page: only scrolling down to it asks for the next page.
    let first = true;
    new IntersectionObserver((seen) => {
        if (first) return (first = false);
        if (seen.some((e) => e.isIntersecting)) next();
    }, { rootMargin: '400px 0px' }).observe(button);
    return button;
}

export default function (host) {
    const { createSignal, createComponent } = { ...host.solid.core, ...host.solid.web };
    const [pages, setPages] = createSignal([]);
    const [state, setState] = createSignal('idle');
    const [pinned, setPinned] = createSignal();
    const kept = new Map();
    // Each shelf's items, from the one request its page makes.
    const ready = new Map();
    let views;

    // Unreadable settings: the home shows without pinned sections rather than not at all.
    host.settings().then((s) => setPinned(String(s.pinned == null ? '' : s.pinned).split(',').map((x) => x.trim()).filter(Boolean)), () => setPinned([]));

    const load = () => {
        if (state() === 'loading' || state() === 'end') return;
        setState('loading');
        const asked = views;
        // A first plan slow to come (TMDB, a large library): the home shows in its own order, and stays so.
        if (!pages().length) setTimeout(() => state() === 'loading' && !pages().length && setState('failed'), 2500);
        // 202: the plan is being made by a task; one retry after a pause, a second 202 fails.
        const get = (again) =>
            host.fetch(`/home?page=${pages().length}&views=${views}`).then((r) =>
                r.status === 202 ? (again || pages().length ? Promise.reject(202) : new Promise((ok) => setTimeout(ok, 1500)).then(() => get(true))) : r.ok ? r.json() : Promise.reject(r.status));
        get(false)
            .then(({ shelves, more }) => {
                if (state() !== 'loading' || asked !== views) return;
                const got = items(host, [...new Set([].concat(...shelves.map((s) => s.items)))]);
                for (const s of shelves) ready.set(s.key, got.then((m) => s.items.map((id) => m.get(id)).filter(Boolean)));
                setPages((p) => [...p, shelves]);
                setState(more ? 'idle' : 'end');
                const ids = [].concat(...shelves.map((s) => s.items.slice(0, 8)));
                if (ids.length) post(host, '/seen', ids);
            })
            .catch(() => state() === 'loading' && asked === views && setState(pages().length ? 'end' : 'failed'));
    };

    const shelf = (s) => {
        if (!kept.has(s.key))
            kept.set(s.key, { key: `rec:${s.key}`, section: 'recommendations', view: () => createComponent(host.ui.Shelf, { title: titleOf(host, s.title), shape: 'portrait', load: () => ready.get(s.key) || Promise.resolve([]) }) });
        return kept.get(s.key);
    };
    // One button for the session: drawn again after each page, a new one would drop the remote's focus to the top of the page.
    let button;
    const next = { key: 'rec:more', section: 'recommendations', view: () => button || (button = more(host, load)) };

    // The titles the user stopped recommending: read once, the menu filter below is synchronous.
    const hidden = new Set();
    host.fetch('/hidden').then((r) => (r.ok ? r.json() : [])).then((ids) => ids.forEach((id) => hidden.add(id))).catch(() => {});
    host.filter('item.menu', (commands, ctx) => {
        const item = ctx && ctx.item;
        if (!item || !['Movie', 'Series'].includes(item.Type)) return commands;
        const off = hidden.has(item.Id);
        const entry = {
            id: 'recommendations.hide',
            group: 'top',
            name: host.t(off ? 'recommendAgain' : 'stopRecommending'),
            icon: off ? 'thumb_up' : 'thumb_down',
            run: () =>
                post(host, `/hidden/${item.Id}`)
                    .then((r) => {
                        if (!r.ok) throw r.status;
                        return r.json();
                    })
                    .then(({ hidden: now }) => {
                        if (now) hidden.add(item.Id);
                        else hidden.delete(item.Id);
                        return 'none';
                    })
                    .catch(() => {
                        host.toast(host.t('failed'), 'error');
                        return 'none';
                    }),
        };
        return [entry, ...commands];
    });

    // Last, so the sections other extensions add are already in the list.
    host.filter('home.sections', (entries) => {
        const latest = entries.filter((e) => e.key.startsWith('latest:')).map((e) => e.key.slice(7)).join(',');
        if (entries.length && latest !== views) {
            views = latest;
            kept.clear();
            // Not while the home computes its list: a signal set here would rerun it mid-way.
            void Promise.resolve().then(() => (setPages([]), setState('idle'), load()));
        }
        const pin = pinned();
        // Until the plan is here the home keeps its own list: dropping shelves already drawn would mount them again (their requests twice).
        if (state() === 'failed' || !pin || !pages().length) return entries;
        const top = entries.filter((e) => pin.includes(e.section));
        const others = new Map(entries.map((e) => [e.key, e]));
        const placed = (page) => page.map((s) => (s.items.length ? shelf(s) : others.get(s.key))).filter(Boolean);
        const [first = [], ...later] = pages();
        // Sections it cannot rank (Mes médias, TV, other extensions') close the first page.
        const loose = entries.filter((e) => !pin.includes(e.section) && !e.key.startsWith('latest:'));
        const tail = state() === 'idle' && pages().length ? [next] : [];
        return [...top, ...placed(first), ...(pages().length ? loose : []), ...[].concat(...later.map(placed)), ...tail];
    }, 100);

}
