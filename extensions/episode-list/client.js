// Episode list in the player's controls, shown for an episode: the season playing, to jump to another of its episodes.
const TICKS_PER_MINUTE = 6e8;
const FIELDS = 'Overview,PrimaryImageAspectRatio';
const ARROWS = ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight'];

let t = () => '';

const rank = (item) => (item.IndexNumber == null ? Infinity : item.IndexNumber);
const bare = (id) => String(id || '').replace(/-/g, '').toLowerCase();

// Pure helpers, kept apart from the DOM.
export const byIndex = (items) => items.slice().sort((a, b) => rank(a) - rank(b));
export const pickSeason = (seasons, current) => byIndex(seasons).find((s) => bare(s.Id) === bare(current)) || byIndex(seasons)[0] || null;
export const minutesOf = (ticks) => Math.round((ticks || 0) / TICKS_PER_MINUTE);

function make(tag, className) {
    const el = document.createElement(tag);
    if (className) el.className = className;
    return el;
}

function icon(name) {
    const el = make('span', 'material-icons');
    el.setAttribute('aria-hidden', 'true');
    el.textContent = name;
    return el;
}

export default function (host) {
    t = host.t;
    const json = (path) => host.api(path).then((r) => (r.ok ? r.json() : Promise.reject(r.status)));

    host.slot('player.controls', (el, ctx) => {
        const itemId = ctx && ctx.itemId;
        const button = make('button', 'icon big episode-list-button');
        button.type = 'button';
        button.dataset.nav = '';
        button.hidden = true;
        button.setAttribute('aria-label', t('label'));
        button.setAttribute('aria-haspopup', 'dialog');
        button.setAttribute('aria-expanded', 'false');
        button.append(icon('view_list'));
        el.append(button);

        let info = null; // { uid, seriesId, seasonId } once the item is an episode
        let panel = null;
        let seq = 0; // numbers the season loads, so a late answer does not overwrite a newer one
        let gone = false;

        function closePanel(focus) {
            if (!panel) return;
            panel.remove();
            panel = null;
            document.removeEventListener('keydown', onKey, true);
            document.removeEventListener('pointerdown', outside, true);
            button.setAttribute('aria-expanded', 'false');
            if (focus) button.focus();
        }

        function outside(e) {
            if (!panel.contains(e.target) && !button.contains(e.target)) closePanel(false);
        }

        function onKey(e) {
            if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                closePanel(true);
                return;
            }
            // The player's own Enter would play or pause over the button's click.
            if (e.key === 'Enter') return e.stopPropagation();
            if (ARROWS.indexOf(e.key) < 0) return;
            // Arrows never reach the player's seek keys; a season picker keeps its own.
            e.stopPropagation();
            if (e.target.tagName === 'SELECT') return;
            const step = { ArrowDown: 1, ArrowUp: -1 }[e.key];
            if (!step) return;
            e.preventDefault();
            const items = Array.from(panel.querySelectorAll('[data-nav]'));
            const i = items.indexOf(document.activeElement);
            const n = items.length;
            items[i < 0 ? (step > 0 ? 0 : n - 1) : (i + step + n) % n].focus();
        }

        function openPanel() {
            seq++;
            panel = make('aside', 'episode-list');
            panel.setAttribute('role', 'dialog');
            panel.setAttribute('aria-label', t('title'));
            panel.tabIndex = -1;
            const head = make('div', 'episode-list-head');
            const season = make('select', 'episode-list-season');
            season.dataset.nav = '';
            season.setAttribute('aria-label', t('season'));
            const close = make('button', 'icon big');
            close.type = 'button';
            close.dataset.nav = '';
            close.setAttribute('aria-label', t('close'));
            close.append(icon('close'));
            const overview = make('p', 'episode-list-overview');
            const list = make('ol', 'episode-list-items');
            head.append(season, close);
            panel.append(head, overview, list);
            document.body.append(panel);
            button.setAttribute('aria-expanded', 'true');
            document.addEventListener('keydown', onKey, true);
            document.addEventListener('pointerdown', outside, true);
            close.addEventListener('click', () => closePanel(true));
            season.addEventListener('change', () => show(season.value));

            const show = (seasonId) => {
                const mine = ++seq;
                list.textContent = '';
                json(`/Shows/${info.seriesId}/Episodes?seasonId=${seasonId}&userId=${info.uid}&fields=${FIELDS}`).then((r) => {
                    if (mine !== seq || !panel) return;
                    byIndex(r.Items).forEach((item) => list.append(row(item)));
                    const current = list.querySelector('.current');
                    if (current) {
                        current.scrollIntoView({ block: 'center' });
                        current.focus();
                    }
                }, (e) => console.error('episode-list', e));
            };

            const row = (item) => {
                const current = bare(item.Id) === bare(info.itemId);
                const li = make('li');
                const b = make('button', 'episode-list-item' + (current ? ' current' : ''));
                b.type = 'button';
                b.dataset.nav = '';
                b.setAttribute('aria-current', String(current));
                const thumb = make('span', 'episode-list-thumb');
                if (item.ImageTags && item.ImageTags.Primary) {
                    const img = make('img');
                    img.loading = 'lazy';
                    img.alt = '';
                    img.src = host.url(`/Items/${item.Id}/Images/Primary?maxWidth=320&tag=${item.ImageTags.Primary}`);
                    thumb.append(img);
                }
                const pct = item.UserData ? item.UserData.PlayedPercentage || 0 : 0;
                if (pct && !item.UserData.Played) {
                    const bar = make('span', 'episode-list-bar');
                    const fill = make('span');
                    fill.style.width = pct + '%';
                    bar.append(fill);
                    thumb.append(bar);
                }
                const text = make('span', 'episode-list-text');
                const title = make('span', 'episode-list-title');
                title.textContent = (item.IndexNumber == null ? '' : item.IndexNumber + '. ') + item.Name;
                const meta = make('span', 'episode-list-meta');
                meta.textContent = t('minutes', { count: minutesOf(item.RunTimeTicks) });
                text.append(title, meta);
                b.append(thumb, text);
                if (item.UserData && item.UserData.Played) {
                    const seen = icon('check_circle');
                    seen.classList.add('episode-list-seen');
                    seen.title = t('seen');
                    b.append(seen);
                }
                const note = () => (overview.textContent = item.Overview || t('noOverview'));
                b.addEventListener('mouseenter', note);
                b.addEventListener('focus', note);
                b.addEventListener('click', () => {
                    closePanel(false);
                    if (current) return;
                    // the player's own switch reports the stop and carries the tracks; the route is the fallback
                    if (ctx && ctx.play) ctx.play(item.Id);
                    else host.visit(`/web/items/${item.Id}/play`, { replace: true });
                });
                li.append(b);
                if (current) note();
                return li;
            };

            json(`/Shows/${info.seriesId}/Seasons?userId=${info.uid}`).then((r) => {
                if (!panel) return;
                const seasons = byIndex(r.Items);
                seasons.forEach((s) => {
                    const option = make('option');
                    option.value = s.Id;
                    option.textContent = s.Name;
                    season.append(option);
                });
                const chosen = pickSeason(seasons, info.seasonId);
                if (!chosen) return;
                season.value = chosen.Id;
                show(chosen.Id);
            }, (e) => console.error('episode-list', e));
        }

        button.addEventListener('click', () => (panel ? closePanel(false) : openPanel()));

        if (itemId) {
            json('/Users/Me')
                .then((me) => json(`/Users/${me.Id}/Items/${itemId}`).then((item) => ({ me, item })))
                .then(({ me, item }) => {
                    if (gone || item.Type !== 'Episode' || !item.SeriesId) return;
                    info = { uid: me.Id, itemId, seriesId: item.SeriesId, seasonId: item.SeasonId };
                    button.hidden = false;
                })
                .catch((e) => console.error('episode-list', e));
        }

        return () => {
            gone = true;
            closePanel(false);
            button.remove();
        };
    });
}
