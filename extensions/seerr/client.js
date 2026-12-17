// Seerr's lists as rows of the app's own cards, tagged with their request status.
const ROWS = {
    trending: ['rows.trending', '/discover/trending'],
    movies: ['rows.movies', '/discover/movies'],
    tv: ['rows.tv', '/discover/tv'],
    upcoming: ['rows.upcoming', '/discover/movies/upcoming'],
    'upcoming-tv': ['rows.upcomingTv', '/discover/tv/upcoming'],
};
const LABELS = ['status.none', 'status.none', 'status.requested', 'status.processing', 'status.partial', 'status.available', 'status.blocked'];
const POSTER = 'https://image.tmdb.org/t/p/w300';
const BACKDROP = 'https://image.tmdb.org/t/p/w1280';
const REQUEST_STATES = { 1: 'requestState.pending', 2: 'requestState.approved', 3: 'requestState.declined', 4: 'requestState.failed', 5: 'requestState.completed' };
const pics = new WeakMap();

const none = () => {};
const all = (undos) => () => undos.forEach((u) => u && u());
const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text ? { textContent: text } : {});
/** A labelled native checkbox drawn as a switch (atoms/switch.css), the switch first. */
const toggle = (text, checked, disabled) => {
    const cb = Object.assign(tag('input', 'switch'), { type: 'checkbox', checked, disabled });
    cb.dataset.nav = '';
    const label = tag('label', 'seerr-season');
    label.append(cb, tag('span', 'seerr-season-name', text));
    return { cb, label };
};
/** A season's status from Seerr's media info: 0 when unknown. */
const seasonStatus = (d, n) => {
    const season = ((d.mediaInfo && d.mediaInfo.seasons) || []).find((x) => x.seasonNumber === n);
    return (season && season.status) || 0;
};
const json = (host, path) => host.fetch(path).then((r) => (r.ok ? r.json() : Promise.reject(r.status)));
const flash = (text) => tag('div', 'alert', text);
const pic = (path, alt) => Object.assign(tag('img', 'poster'), { src: POSTER + path, alt });
const duration = (host, m) => [m >= 60 && host.t('duration.hours', { count: Math.floor(m / 60) }), m % 60 && host.t('duration.minutes', { count: m % 60 })].filter(Boolean).join(' ');

/** The app's card entry for a Seerr movie, show or person. */
export function entry(media) {
    const type = media.mediaType || (media.firstAirDate !== undefined ? 'tv' : 'movie');
    const year = (media.releaseDate || media.firstAirDate || '').slice(0, 4);
    return {
        Id: `seerr-${type}-${media.id}`,
        Name: media.title || media.name,
        Type: { movie: 'Movie', tv: 'Series', person: 'Person' }[type],
        ProductionYear: Number(year) || undefined,
        Seerr: { type, id: media.id, status: (media.mediaInfo && media.mediaInfo.status) || 0 },
    };
}

export const card = (host, item, image) =>
    host.solid.web.createComponent(host.ui.Card, { item, image, href: `/web/extensions/seerr/${item.Seerr.type}/${item.Seerr.id}`, actions: false, selectable: false });

const wrap = (media) => {
    const item = entry(media);
    const path = media.posterPath || media.profilePath;
    pics.set(item, path ? POSTER + path : null);
    return item;
};
const cardOf = (host) => (item) => card(host, item, pics.get(item));

/** The user's requested movies and shows, `[]` without a Seerr account. */
export async function mine(host) {
    const r = await host.fetch('/my-requests', { cache: 'no-cache' });
    if (!r.ok) return [];
    const { results = [] } = await r.json();
    const found = await Promise.all(
        results.map(({ media }) =>
            host.fetch(`/${media.mediaType}/${media.tmdbId}`).then((d) => (d.ok ? d.json() : null)).then((body) => body && { ...body, mediaType: media.mediaType }),
        ),
    );
    return found.filter(Boolean);
}

export function grid(host, el, items) {
    return host.mount(el, host.ui.Grid, { items: items.map(wrap), card: cardOf(host) });
}

const get = (host, path, pick = (b) => b.results || []) =>
    host.fetch(path).then((r) => (r.ok ? r.json() : null)).then((b) => (b ? pick(b) : []));

/** Loads into a child of `el`, then draws it there; the undo drops the load's answer or removes the draw. */
function lazy(el, load, draw) {
    // No AbortController in Chrome 61: an answer coming after the undo is ignored instead.
    const signal = { aborted: false };
    const box = tag('div');
    let undo;
    el.append(box);
    load(signal).then((data) => signal.aborted || (undo = draw(box, data)), none);
    return () => ((signal.aborted = true), typeof undo === 'function' && undo(), box.remove());
}

export function row(host, el, title, path, pick, href, people) {
    return lazy(
        el,
        () => (typeof path === 'function' ? path() : get(host, path, pick)),
        (box, list) => {
            const items = list.filter((m) => people || m.mediaType !== 'person').slice(0, 20).map(wrap);
            if (items.length) return host.mount(box, host.ui.Row, { title, href, items, card: cardOf(host) });
        },
    );
}

function homeRow(host, el, key) {
    if (ROWS[key]) return row(host, el, host.t(ROWS[key][0]), ROWS[key][1]);
    if (key === 'requests') return row(host, el, host.t('rows.requests'), () => mine(host), undefined, '/web/extensions/seerr/requests');
}

/** `lazy` for a page: a failed load shows an alert in place of its content. */
function loaded(host, el, load, draw) {
    return lazy(
        el,
        (signal) => load(signal).then((data) => ({ data }), () => ({ failed: !signal.aborted })),
        (box, { data, failed }) => (failed ? box.append(flash(host.t('unreachable'))) : data && draw(box, data)),
    );
}

/** POSTs a request; resolves to the error text, or `''` once it is sent. */
const send = (host, type, id, seasons) =>
    host.fetch('/request', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ mediaType: type, mediaId: id, seasons }),
    }).then(
        (r) => (r.ok ? '' : r.status === 403 ? host.t('noAccount') : r.status === 502 ? r.text().then((message) => host.t('seerrRefused', { message })) : host.t('requestFailed')),
        () => host.t('unreachable'),
    );

/** Seerr's season picker, a dialog on the body: the checked seasons are requested, then `sent(all)` runs, `all` when no season is left free. Its undo closes it. */
function askSeasons(host, d, sent) {
    let open = true;
    const body = tag('div');
    const list = tag('div', 'seerr-seasons-list');
    const seasons = (d.seasons || []).filter((x) => x.seasonNumber > 0).map(({ seasonNumber: n, episodeCount }) => {
        const taken = seasonStatus(d, n);
        const s = toggle(host.t('seasonNumber', { number: n }), taken >= 2, taken >= 2);
        s.label.append(tag('span', 'seerr-season-count', host.t('episodeCount', { count: episodeCount })));
        if (taken >= 2) s.label.append(tag('span', `seerr-tag seerr-tag-${taken}`, host.t(LABELS[taken])));
        return { n, ...s };
    });
    const free = seasons.filter((s) => !s.cb.disabled);
    const master = toggle(host.t('allSeasons'), false, false);
    master.label.classList.add('seerr-season-all');
    const cancel = tag('button', 'btn', host.t('cancel'));
    const submit = tag('button', 'btn primary', host.t('request'));
    const sync = () => {
        master.cb.checked = free.length > 0 && free.every((s) => s.cb.checked);
        master.cb.disabled = !free.length;
        submit.disabled = !free.some((s) => s.cb.checked);
    };
    const wrap = tag('div');
    const close = () => {
        if (!open) return;
        open = false;
        dispose();
        wrap.remove();
    };
    master.cb.onchange = () => (free.forEach((s) => (s.cb.checked = master.cb.checked)), sync());
    seasons.forEach((s) => (s.cb.onchange = sync));
    cancel.onclick = close;
    submit.onclick = () => {
        submit.disabled = true;
        const asked = free.filter((s) => s.cb.checked).map((s) => s.n);
        send(host, 'tv', d.id, asked).then((err) => {
            if (!open) return;
            if (err) return (body.lastChild !== list && body.lastChild.remove(), body.append(flash(err)), sync());
            // The asked seasons now show as requested when the dialog opens again.
            const info = d.mediaInfo || (d.mediaInfo = {});
            info.seasons = (info.seasons || []).filter((x) => asked.indexOf(x.seasonNumber) < 0).concat(asked.map((n) => ({ seasonNumber: n, status: 2 })));
            close();
            sent(asked.length === free.length);
        });
    };
    list.append(master.label, ...seasons.map((s) => s.label));
    body.append(list);
    sync();
    document.body.append(wrap);
    const dispose = host.mount(wrap, host.ui.Dialog, { title: host.t('requestSeasons'), onClose: close, children: body, footer: [cancel, submit] });
    return close;
}

/** The library's copy of a Seerr title, found by its TMDB id; `null` when absent or when the search fails. */
function inLibrary(host, d, type) {
    const kind = type === 'movie' ? 'Movie' : 'Series';
    const names = [d.title || d.name, d.originalTitle || d.originalName].filter((n, i, all) => n && all.indexOf(n) === i);
    const find = (name) =>
        host.api(`/Items?searchTerm=${encodeURIComponent(name)}&IncludeItemTypes=${kind}&Recursive=true&Fields=ProviderIds&Limit=20`, { cache: 'no-cache' })
            .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
            .then((b) => (b.Items || []).find((x) => x.ProviderIds && x.ProviderIds.Tmdb === String(d.id)), () => null);
    return Promise.all(names.map(find)).then((hits) => hits.find(Boolean) || null);
}

function detail(host, el, type, id) {
    const abort = { aborted: false };
    let undo = none;
    let shut = none;
    const show = (note) => {
        undo();
        undo = loaded(
            host,
            el,
            () => json(host, `/${type}/${id}`).then((d) => inLibrary(host, d, type).then((hit) => ({ d, hit }))),
            (box, { d, hit }) => (hit ? host.visit(`/web/items/${hit.Id}`, { replace: true }) : draw(box, d, note)),
        );
    };
    const form = (d) => {
        const frm = tag('div', 'stack');
        const btn = tag('button', 'btn primary', host.t('request'));
        btn.onclick = () => {
            if (type === 'tv') return (shut = askSeasons(host, d, () => show(host.t('sent'))));
            btn.disabled = true;
            send(host, type, d.id, []).then((err) => {
                if (abort.aborted) return;
                if (!err) return show(host.t('sent'));
                frm.append(flash(err));
                btn.disabled = false;
            });
        };
        frm.append(btn);
        return frm;
    };
    const draw = (box, d, note) => {
        box.className = 'seerr-page';
        const info = d.mediaInfo || {};
        const s = info.status === 7 ? 0 : info.status || 0;
        const hero = tag('header', 'seerr-hero');
        const year = (d.releaseDate || d.firstAirDate || '').slice(0, 4);
        const length = type === 'movie' ? duration(host, d.runtime) : d.numberOfSeasons && host.t('seasonCount', { count: d.numberOfSeasons });
        const reqs = info.requests || [];
        if (d.backdropPath) box.append(Object.assign(tag('img', 'seerr-backdrop anim-backdrop'), { src: BACKDROP + d.backdropPath, alt: '' }));
        else if (d.posterPath) hero.append(pic(d.posterPath, d.title || d.name));
        if (d.backdropPath) hero.classList.add('seerr-over');
        hero.append(
            tag('h1', 'seerr-title', d.title || d.name),
            tag('div', 'seerr-meta', [year, length, (d.genres || []).map((g) => g.name).join(' · ')].filter(Boolean).join(' · ')),
            tag('span', `seerr-tag seerr-tag-${s}`, host.t(LABELS[s] || LABELS[0])),
        );
        if (note) hero.append(flash(note));
        if (s < 5 && !(type === 'movie' && [2, 3].includes(s))) hero.append(form(d));
        box.append(hero, tag('p', 'seerr-overview', d.overview));
        if (reqs.length) {
            const list = tag('ul', 'seerr-requests');
            list.append(
                ...reqs.map((r) =>
                    tag('li', '', [r.requestedBy && r.requestedBy.displayName, host.date(r.createdAt), REQUEST_STATES[r.status] && host.t(REQUEST_STATES[r.status]), type === 'tv' && r.seasons && r.seasons.length && host.t('seasonsOf', { list: r.seasons.map((x) => x.seasonNumber).join(', ') })].filter(Boolean).join(' · ')),
                ),
            );
            box.append(tag('h2', 'section-title', host.t('requests')), list);
        }
        const cast = ((d.credits && d.credits.cast) || []).map((p) => ({ ...p, mediaType: 'person' }));
        return all([
            row(host, box, host.t('cast'), () => Promise.resolve(cast), undefined, undefined, true),
            row(host, box, host.t('recommendations'), `/${type}/${id}/recommendations`),
            row(host, box, host.t('similar'), `/${type}/${id}/similar`),
        ]);
    };
    show();
    return () => ((abort.aborted = true), undo(), shut());
}

function person(host, el, id) {
    return loaded(
        host,
        el,
        () => Promise.all([json(host, `/person/${id}`), json(host, `/person/${id}/combined_credits`)]),
        (box, [p, c]) => {
            const head = tag('header', 'seerr-hero');
            if (p.profilePath) head.append(pic(p.profilePath, p.name));
            head.append(tag('h1', 'seerr-title', p.name), tag('div', 'seerr-meta', [p.birthday && host.date(p.birthday), p.placeOfBirth].filter(Boolean).join(' · ')));
            const films = [...new Map((c.cast || []).map((m) => [m.id, m])).values()].sort((x, y) => (y.popularity || 0) - (x.popularity || 0));
            const part = tag('div');
            box.append(head, tag('p', 'seerr-overview seerr-bio', p.biography), part);
            return grid(host, part, films);
        },
    );
}

function requests(host, el) {
    return loaded(host, el, () => mine(host), (box, list) => {
        const part = tag('div');
        box.append(tag('h1', 'section-title', host.t('myRequests')), part);
        return list.length ? grid(host, part, list) : part.append(tag('div', 'empty', host.t('noRequests')));
    });
}

function missing(host, el) {
    const box = tag('div', 'empty', host.t('notFound'));
    el.append(box);
    return () => box.remove();
}

/** Draws the page at `/web/extensions/seerr/<path>`; returns its undo. */
function page(host, el, path) {
    const [kind, a] = path.split('/');
    if (kind === 'movie' || kind === 'tv') return detail(host, el, kind, a);
    if (kind === 'person') return person(host, el, a);
    if (kind === 'requests') return requests(host, el);
    return missing(host, el);
}

export default async function (host) {
    const settings = await host.settings();
    // One home section per row, made once so the home keeps it drawn when its list changes.
    const rows = String(settings.home_rows || '').split(',').map((k) => k.trim()).filter(Boolean).map((key) => ({
        key: `seerr:${key}`,
        section: 'seerr',
        view: () => {
            const el = document.createElement('div');
            const undo = homeRow(host, el, key);
            host.solid.core.onCleanup(() => undo && undo());
            return el;
        },
    }));
    host.filter('home.sections', (entries) => [...entries, ...rows]);
    host.slot('card.badges', (el, item) => {
        if (!item || !item.Seerr || item.Seerr.type === 'person') return none;
        const { status } = item.Seerr;
        const badge = tag('span', `seerr-tag seerr-tag-${status}`, host.t(LABELS[status] || LABELS[0]));
        el.append(badge);
        return () => badge.remove();
    });
    if (settings.search !== false)
        host.slot('search.results', (el, ctx) => {
            const term = ctx && (typeof ctx.term === 'function' ? ctx.term() : ctx.term);
            if (!term || term.trim().length < 2) return none;
            return row(host, el, host.t('rows.search'),`/search?query=${encodeURIComponent(term.trim())}&page=1`, (b) => (b.results || []).filter((m) => !m.mediaInfo || m.mediaInfo.status !== 5));
        });
    if (settings.item_sections !== false)
        host.slot('item.sections', (el, item) => {
            const tmdb = item && item.ProviderIds && item.ProviderIds.Tmdb;
            const kind = item && { Movie: 'movie', Series: 'tv' }[item.Type];
            if (tmdb && kind) return all([row(host, el, host.t('rows.recommendations'), `/${kind}/${tmdb}/recommendations`), row(host, el, host.t('rows.similar'), `/${kind}/${tmdb}/similar`)]);
            if (tmdb && item.Type === 'Person')
                return row(host, el, host.t('rows.filmography'),`/person/${tmdb}/combined_credits`, (b) =>
                    [...new Map((b.cast || []).filter((m) => !m.mediaInfo || m.mediaInfo.status !== 5).map((m) => [m.id, m])).values()].sort((x, y) => (y.popularity || 0) - (x.popularity || 0)));
            return none;
        });
    host.slot('item.actions', (el, item) => {
        const tmdb = item && item.Type === 'Series' && item.ProviderIds && item.ProviderIds.Tmdb;
        if (!tmdb) return none;
        return lazy(el, () => json(host, `/tv/${tmdb}`), (box, d) => {
            if (!(d.seasons || []).some((x) => x.seasonNumber > 0 && seasonStatus(d, x.seasonNumber) < 2)) return;
            box.className = 'contents';
            const btn = tag('button', 'focusable seerr-more', host.t('requestMore'));
            btn.dataset.nav = '';
            let shut = none;
            btn.onclick = () => (shut = askSeasons(host, d, (all) => all && box.replaceChild(tag('span', 'seerr-tag seerr-tag-2 seerr-more-tag', host.t(LABELS[2])), btn)));
            box.append(btn);
            return () => shut();
        });
    });
    host.page((el, path) => page(host, el, path));
}
