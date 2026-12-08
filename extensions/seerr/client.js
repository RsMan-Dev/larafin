// Seerr's lists as rows of the app's own cards, tagged with their request status.
const ROWS = {
    trending: ['Tendances', '/discover/trending'],
    movies: ['Films populaires', '/discover/movies'],
    tv: ['Séries populaires', '/discover/tv'],
    upcoming: ['Films à venir', '/discover/movies/upcoming'],
    'upcoming-tv': ['Séries à venir', '/discover/tv/upcoming'],
};
const GENRES = { 'movie-genres': ['movie', 'Genres de films · Seerr'], 'tv-genres': ['tv', 'Genres de séries · Seerr'] };
export const NETWORKS = [
    { id: 213, name: 'Netflix' },
    { id: 49, name: 'HBO' },
    { id: 2739, name: 'Disney+' },
    { id: 2552, name: 'Apple TV+' },
    { id: 1024, name: 'Prime Video' },
];
export const STUDIOS = [
    { id: 420, name: 'Marvel Studios' },
    { id: 3, name: 'Pixar' },
    { id: 174, name: 'Warner Bros.' },
    { id: 33, name: 'Universal' },
    { id: 41077, name: 'A24' },
];
const LINKS = {
    networks: ['Diffuseurs · Seerr', NETWORKS, '/web/extensions/seerr/network'],
    studios: ['Studios · Seerr', STUDIOS, '/web/extensions/seerr/studio'],
};
const LABELS = ['Demander', 'Demander', 'Demandé', 'Traitement en cours', 'Partiellement disponible', 'Disponible'];
const POSTER = 'https://image.tmdb.org/t/p/w300';
const BACKDROP = 'https://image.tmdb.org/t/p/w1280';
const REQUEST_STATES = { 1: 'En attente de validation', 2: 'Validée', 3: 'Refusée', 4: 'Échouée', 5: 'Terminée' };
const pics = new WeakMap();

const none = () => {};
const all = (undos) => () => undos.forEach((u) => u?.());
const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
/** A button-like link that the app's router visits. */
const anchor = (host, text, href) => {
    const a = Object.assign(tag('a', 'btn', text), { href });
    a.onclick = (e) => (e.preventDefault(), host.visit(a.href));
    return a;
};
const json = (host, path, signal) => host.fetch(path, { signal, cache: 'no-cache' }).then((r) => (r.ok ? r.json() : Promise.reject(r.status)));
const flash = (text) => tag('div', 'alert', text);
const pic = (path, alt) => Object.assign(tag('img', 'poster'), { src: POSTER + path, alt });
const duration = (m) => [m >= 60 && `${Math.floor(m / 60)} h`, m % 60 && `${m % 60} min`].filter(Boolean).join(' ');
const named = (list, id, fallback) => list.find((x) => String(x.id) === id)?.name ?? fallback;

/** The app's card entry for a Seerr movie, show or person. */
export function entry(media) {
    const type = media.mediaType ?? (media.firstAirDate !== undefined ? 'tv' : 'movie');
    const year = (media.releaseDate ?? media.firstAirDate ?? '').slice(0, 4);
    return {
        Id: `seerr-${type}-${media.id}`,
        Name: media.title ?? media.name,
        Type: { movie: 'Movie', tv: 'Series', person: 'Person' }[type],
        ProductionYear: Number(year) || undefined,
        Seerr: { type, id: media.id, status: media.mediaInfo?.status ?? 0 },
    };
}

export const card = (host, item, image) =>
    host.solid.web.createComponent(host.ui.Card, { item, image, href: `/web/extensions/seerr/${item.Seerr.type}/${item.Seerr.id}`, actions: false, selectable: false });

const wrap = (media) => {
    const item = entry(media);
    const path = media.posterPath ?? media.profilePath;
    pics.set(item, path ? POSTER + path : null);
    return item;
};
const cardOf = (host) => (item) => card(host, item, pics.get(item));

/** The user's requested movies and shows, `[]` without a Seerr account. */
export async function mine(host, signal) {
    const r = await host.fetch('/my-requests', { signal, cache: 'no-cache' });
    if (!r.ok) return [];
    const { results = [] } = await r.json();
    const found = await Promise.all(
        results.map(({ media }) =>
            host.fetch(`/${media.mediaType}/${media.tmdbId}`, { signal }).then((d) => (d.ok ? d.json() : null)).then((body) => body && { ...body, mediaType: media.mediaType }),
        ),
    );
    return found.filter(Boolean);
}

export function grid(host, el, items) {
    return host.mount(el, host.ui.Grid, { items: items.map(wrap), card: cardOf(host) });
}

const get = (host, path, signal, pick = (b) => b.results ?? []) =>
    host.fetch(path, { signal }).then((r) => (r.ok ? r.json() : null)).then((b) => (b ? pick(b) : []));

/** Loads into a child of `el`, then draws it there; the undo aborts the load or removes the draw. */
function lazy(el, load, draw) {
    const abort = new AbortController();
    const box = tag('div');
    let undo;
    el.append(box);
    load(abort.signal).then((data) => (undo = draw(box, data)), none);
    return () => (abort.abort(), typeof undo === 'function' && undo(), box.remove());
}

export function row(host, el, title, path, pick, href, people) {
    return lazy(
        el,
        (signal) => (typeof path === 'function' ? path(signal) : get(host, path, signal, pick)),
        (box, list) => {
            const items = list.filter((m) => people || m.mediaType !== 'person').slice(0, 20).map(wrap);
            if (items.length) return host.mount(box, host.ui.Row, { title, href, items, card: cardOf(host) });
        },
    );
}

function links(host, el, title, list, base) {
    const section = tag('section', 'seerr-links');
    section.append(tag('h2', 'section-title', title), ...list.map(({ id, name }) => anchor(host, name, `${base}/${id}`)));
    el.append(section);
    return () => section.remove();
}

function homeRow(host, el, key) {
    if (ROWS[key]) return row(host, el, `${ROWS[key][0]} · Seerr`, ROWS[key][1]);
    if (key === 'requests') return row(host, el, 'Mes demandes · Seerr', (signal) => mine(host, signal), undefined, '/web/extensions/seerr/requests');
    if (GENRES[key]) {
        const [type, title] = GENRES[key];
        return lazy(el, (signal) => get(host, `/genres/${type}`, signal, (b) => b), (box, list) => {
            if (list.length) return links(host, box, title, list, `/web/extensions/seerr/genre/${type}`);
        });
    }
    // Shown once Seerr answers, so an unreachable Seerr leaves no links to dead pages.
    if (LINKS[key]) return lazy(el, (signal) => host.fetch('/genres/movie', { signal }).then((r) => r.ok), (box, up) => up && links(host, box, ...LINKS[key]));
}

/** `lazy` for a page: a failed load shows an alert in place of its content. */
function loaded(el, load, draw) {
    return lazy(
        el,
        (signal) => load(signal).then((data) => ({ data }), () => ({ failed: !signal.aborted })),
        (box, { data, failed }) => (failed ? box.append(flash('Seerr ne répond pas.')) : data && draw(box, data)),
    );
}

function detail(host, el, type, id) {
    const abort = new AbortController();
    let undo = none;
    const show = (note) => {
        undo();
        undo = loaded(el, (signal) => json(host, `/${type}/${id}`, signal), (box, d) => draw(box, d, note));
    };
    const form = (d) => {
        const frm = tag('div', 'stack');
        const seasons = tag('div', 'seerr-seasons');
        const picks = (d.seasons ?? []).filter((x) => x.seasonNumber > 0).map(({ seasonNumber: n }) => {
            const taken = (d.mediaInfo?.seasons ?? []).find((x) => x.seasonNumber === n)?.status ?? 0;
            const cb = Object.assign(tag('input'), { type: 'checkbox', checked: taken < 2, disabled: taken >= 2 });
            const label = tag('label', 'check');
            label.append(cb, `Saison ${n}`);
            seasons.append(label);
            return { n, cb };
        });
        const btn = tag('button', 'btn primary', type === 'tv' ? 'Demander les saisons cochées' : 'Demander');
        const sync = () => (btn.disabled = type === 'tv' && !picks.some((p) => p.cb.checked));
        picks.forEach((p) => (p.cb.onchange = sync));
        btn.onclick = () => {
            btn.disabled = true;
            const asked = picks.filter((p) => p.cb.checked).map((p) => p.n);
            host.fetch('/request', {
                method: 'POST',
                headers: { 'Content-Type': 'application/json' },
                body: JSON.stringify({ mediaType: type, mediaId: d.id, seasons: asked }),
                signal: abort.signal,
            }).then(
                (r) => {
                    if (r.ok) return show('Demande envoyée.');
                    frm.append(flash(r.status === 403 ? 'Aucun compte Seerr ne porte votre nom.' : 'La demande a échoué.'));
                    sync();
                },
                () => {
                    if (abort.signal.aborted) return;
                    frm.append(flash('Seerr ne répond pas.'));
                    sync();
                },
            );
        };
        sync();
        frm.append(seasons, btn);
        return frm;
    };
    const draw = (box, d, note) => {
        box.className = 'seerr-page';
        const s = d.mediaInfo?.status ?? 0;
        const hero = tag('header', 'seerr-hero');
        const year = (d.releaseDate ?? d.firstAirDate ?? '').slice(0, 4);
        const length = type === 'movie' ? duration(d.runtime) : d.numberOfSeasons && `${d.numberOfSeasons} saison${d.numberOfSeasons > 1 ? 's' : ''}`;
        const reqs = d.mediaInfo?.requests ?? [];
        if (d.backdropPath) box.append(Object.assign(tag('img', 'seerr-backdrop anim-backdrop'), { src: BACKDROP + d.backdropPath, alt: '' }));
        else if (d.posterPath) hero.append(pic(d.posterPath, d.title ?? d.name));
        if (d.backdropPath) hero.classList.add('seerr-over');
        hero.append(
            tag('h1', 'seerr-title', d.title ?? d.name),
            tag('div', 'seerr-meta', [year, length, (d.genres ?? []).map((g) => g.name).join(' · ')].filter(Boolean).join(' · ')),
            tag('span', `seerr-tag seerr-tag-${s}`, LABELS[s] ?? LABELS[0]),
        );
        if (note) hero.append(flash(note));
        if (d.mediaInfo?.jellyfinMediaId) hero.append(anchor(host, 'Voir dans la bibliothèque', `/web/items/${d.mediaInfo.jellyfinMediaId}`));
        if (s < 5 && !(type === 'movie' && [2, 3].includes(s))) hero.append(form(d));
        box.append(hero, tag('p', 'seerr-overview', d.overview));
        if (reqs.length) {
            const list = tag('ul', 'seerr-requests');
            list.append(
                ...reqs.map((r) =>
                    tag('li', '', [r.requestedBy?.displayName, new Date(r.createdAt).toLocaleDateString('fr-FR'), REQUEST_STATES[r.status], type === 'tv' && r.seasons?.length && `saisons ${r.seasons.map((x) => x.seasonNumber).join(', ')}`].filter(Boolean).join(' · ')),
                ),
            );
            box.append(tag('h2', 'section-title', 'Demandes'), list);
        }
        const cast = (d.credits?.cast ?? []).map((p) => ({ ...p, mediaType: 'person' }));
        return all([
            row(host, box, 'Distribution', () => Promise.resolve(cast), undefined, undefined, true),
            row(host, box, 'Recommandations', `/${type}/${id}/recommendations`),
            row(host, box, 'Similaires', `/${type}/${id}/similar`),
        ]);
    };
    show();
    return () => (abort.abort(), undo());
}

function person(host, el, id) {
    return loaded(
        el,
        (signal) => Promise.all([json(host, `/person/${id}`, signal), json(host, `/person/${id}/combined_credits`, signal)]),
        (box, [p, c]) => {
            const head = tag('header', 'seerr-hero');
            if (p.profilePath) head.append(pic(p.profilePath, p.name));
            head.append(tag('h1', 'seerr-title', p.name), tag('div', 'seerr-meta', [p.birthday && new Date(p.birthday).toLocaleDateString('fr-FR'), p.placeOfBirth].filter(Boolean).join(' · ')));
            const films = [...new Map((c.cast ?? []).map((m) => [m.id, m])).values()].sort((x, y) => (y.popularity ?? 0) - (x.popularity ?? 0));
            const part = tag('div');
            box.append(head, tag('p', 'seerr-overview seerr-bio', p.biography), part);
            return grid(host, part, films);
        },
    );
}

function requests(host, el) {
    return loaded(el, (signal) => mine(host, signal), (box, list) => {
        const part = tag('div');
        box.append(tag('h1', 'section-title', 'Mes demandes'), part);
        return list.length ? grid(host, part, list) : part.append(tag('div', 'empty', 'Aucune demande.'));
    });
}

/** Grid pages of a Seerr listing, each `Plus` press adds the next one. */
function paged(host, el, title, base) {
    const abort = new AbortController();
    const box = tag('div', 'stack');
    const more = tag('button', 'btn seerr-more', 'Plus');
    const head = tag('h1', 'section-title', title);
    const undos = [];
    let next = 1;
    const add = () => {
        const n = next;
        more.disabled = true;
        host.fetch(`${base}?page=${n}`, { signal: abort.signal })
            .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
            .then(
                (b) => {
                    const name = (b.genre ?? b.network ?? b.studio)?.name;
                    if (name) head.textContent = name;
                    const part = tag('div');
                    more.before(part);
                    undos.push(grid(host, part, b.results ?? []));
                    next = n + 1;
                    more.hidden = next > (b.totalPages ?? 1);
                    more.disabled = false;
                },
                () => {
                    if (!abort.signal.aborted) more.before(flash('Seerr ne répond pas.'));
                    more.disabled = false;
                },
            );
    };
    more.onclick = add;
    box.append(head, more);
    el.append(box);
    add();
    const done = all(undos);
    return () => (abort.abort(), done(), box.remove());
}

function missing(el) {
    const box = tag('div', 'empty', 'Page introuvable.');
    el.append(box);
    return () => box.remove();
}

/** Draws the page at `/web/extensions/seerr/<path>`; returns its undo. */
function page(host, el, path) {
    const [kind, a, b] = path.split('/');
    if (kind === 'movie' || kind === 'tv') return detail(host, el, kind, a);
    if (kind === 'person') return person(host, el, a);
    if (kind === 'requests') return requests(host, el);
    if (kind === 'genre') return paged(host, el, 'Genre', `/discover/${a === 'tv' ? 'tv' : 'movies'}/genre/${b}`);
    if (kind === 'network') return paged(host, el, named(NETWORKS, a, 'Diffuseur'), `/discover/tv/network/${a}`);
    if (kind === 'studio') return paged(host, el, named(STUDIOS, a, 'Studio'), `/discover/movies/studio/${a}`);
    return missing(el);
}

export default async function (host) {
    const settings = await host.settings();
    // One home section per row, made once so the home keeps it drawn when its list changes.
    const rows = String(settings.home_rows ?? '').split(',').map((k) => k.trim()).filter(Boolean).map((key) => ({
        key: `seerr:${key}`,
        section: 'seerr',
        view: () => {
            const el = document.createElement('div');
            const undo = homeRow(host, el, key);
            host.solid.core.onCleanup(() => undo?.());
            return el;
        },
    }));
    host.filter('home.sections', (entries) => [...entries, ...rows]);
    host.slot('card.badges', (el, item) => {
        if (!item?.Seerr || item.Seerr.type === 'person') return none;
        const { status } = item.Seerr;
        const badge = tag('span', `seerr-tag seerr-tag-${status}`, LABELS[status] ?? LABELS[0]);
        el.append(badge);
        return () => badge.remove();
    });
    if (settings.search !== false)
        host.slot('search.results', (el, ctx) => {
            const term = typeof ctx?.term === 'function' ? ctx.term() : ctx?.term;
            if (!term || term.trim().length < 2) return none;
            return row(host, el, 'À demander · Seerr', `/search?query=${encodeURIComponent(term.trim())}&page=1`, (b) => (b.results ?? []).filter((m) => m.mediaInfo?.status !== 5));
        });
    if (settings.item_sections !== false)
        host.slot('item.sections', (el, item) => {
            const tmdb = item?.ProviderIds?.Tmdb;
            const kind = { Movie: 'movie', Series: 'tv' }[item?.Type];
            if (tmdb && kind) return all([row(host, el, 'Recommandations · Seerr', `/${kind}/${tmdb}/recommendations`), row(host, el, 'Similaires · Seerr', `/${kind}/${tmdb}/similar`)]);
            if (tmdb && item.Type === 'Person')
                return row(host, el, 'Filmographie à demander · Seerr', `/person/${tmdb}/combined_credits`, (b) =>
                    [...new Map((b.cast ?? []).filter((m) => m.mediaInfo?.status !== 5).map((m) => [m.id, m])).values()].sort((x, y) => (y.popularity ?? 0) - (x.popularity ?? 0)));
            return none;
        });
    host.page((el, path) => page(host, el, path));
}
