// Seerr's lists drawn as rows of posters; a title not in the library gets a request button.
const ROWS = {
    trending: ['Tendances', '/discover/trending'],
    movies: ['Films populaires', '/discover/movies'],
    tv: ['Séries populaires', '/discover/tv'],
    upcoming: ['Films à venir', '/discover/movies/upcoming'],
    'upcoming-tv': ['Séries à venir', '/discover/tv/upcoming'],
};
const STATUS = { 2: 'Demandé', 3: 'En cours', 4: 'Partiel', 5: 'Disponible' };
const POSTER = 'https://image.tmdb.org/t/p/w300';

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});

function card(host, media) {
    const type = media.mediaType ?? (media.firstAirDate !== undefined ? 'tv' : 'movie');
    const box = tag('div', 'seerr-card');
    const img = tag('div', 'seerr-poster');
    if (media.posterPath) img.append(Object.assign(tag('img'), { src: POSTER + media.posterPath, loading: 'lazy', alt: '' }));
    const year = (media.releaseDate ?? media.firstAirDate ?? '').slice(0, 4);
    box.append(img, tag('div', 'seerr-title', media.title ?? media.name ?? ''), tag('div', 'seerr-year', year));
    const status = media.mediaInfo?.status;
    if (STATUS[status]) box.append(tag('span', 'seerr-status', STATUS[status]));
    else if (type === 'movie' || type === 'tv') {
        const button = tag('button', 'seerr-request', 'Demander');
        button.type = 'button';
        button.onclick = async () => {
            button.disabled = true;
            const r = await host.fetch('/request', { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify({ mediaType: type, mediaId: media.id }) });
            button.textContent = r.ok ? 'Demandé' : r.status === 403 ? 'Pas de compte Seerr' : 'Échec';
            button.disabled = r.ok;
        };
        box.append(button);
    }
    return box;
}

/** A titled row filled from `path`; the request is dropped when the slot goes away. */
function row(host, el, title, path, pick = (body) => body.results ?? []) {
    const abort = new AbortController();
    const section = tag('section', 'seerr-row');
    host.fetch(path, { signal: abort.signal })
        .then((r) => (r.ok ? r.json() : null))
        .then((body) => {
            const list = body ? pick(body).filter((m) => m.mediaType !== 'person') : [];
            if (!list.length) return;
            const scroller = tag('div', 'seerr-scroller');
            scroller.append(...list.slice(0, 20).map((m) => card(host, m)));
            section.append(tag('h2', 'seerr-heading', title), scroller);
        }, () => {});
    el.append(section);
    return () => (abort.abort(), section.remove());
}

const all = (undos) => () => undos.forEach((u) => u?.());

export default async function (host) {
    const settings = await host.settings();
    host.slot('home.sections', (el) => all(String(settings.home_rows ?? '').split(',').map((k) => ROWS[k.trim()]).filter(Boolean).map(([title, path]) => row(host, el, `${title} · Seerr`, path))));
    if (settings.search !== false)
        host.slot('search.results', (el, ctx) => {
            const term = typeof ctx?.term === 'function' ? ctx.term() : ctx?.term;
            if (!term || term.trim().length < 2) return;
            return row(host, el, 'À demander · Seerr', `/search?query=${encodeURIComponent(term.trim())}&page=1`, (b) => (b.results ?? []).filter((m) => m.mediaInfo?.status !== 5));
        });
    if (settings.item_sections !== false)
        host.slot('item.sections', (el, item) => {
            const tmdb = item?.ProviderIds?.Tmdb;
            if (!tmdb) return;
            if (item.Type === 'Movie') return row(host, el, 'Recommandations · Seerr', `/movie/${tmdb}/recommendations`);
            if (item.Type === 'Series') return row(host, el, 'Recommandations · Seerr', `/tv/${tmdb}/recommendations`);
            if (item.Type === 'Person')
                return row(host, el, 'Filmographie à demander · Seerr', `/person/${tmdb}/combined_credits`, (b) =>
                    [...new Map((b.cast ?? []).filter((m) => m.mediaInfo?.status !== 5).map((m) => [m.id, m])).values()].sort((x, y) => (y.popularity ?? 0) - (x.popularity ?? 0)));
        });
}
