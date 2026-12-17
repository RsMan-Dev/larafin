// The playback statistics for administrators, at /web/extensions/playback-stats/: totals, time per user, top items, days,
// hours, weekdays, kinds and clients as bars, then the latest plays. Plain DOM, bars as inline widths.

const refill = (el, ...nodes) => {
    while (el.firstChild) el.removeChild(el.firstChild);
    nodes.forEach((n) => el.appendChild(n));
};

const DAYS = [7, 30, 90, 365];
const WEEK = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun'];

const tag = (name, className, text) => Object.assign(document.createElement(name), className ? { className } : {}, text == null ? {} : { textContent: text });
const navLink = (href, icon, label) => {
    const a = Object.assign(document.createElement('a'), { className: 'drawer-entry', href });
    a.dataset.nav = '';
    const i = Object.assign(document.createElement('span'), { className: 'material-icons mr-4 text-muted', textContent: icon });
    i.setAttribute('aria-hidden', 'true');
    a.append(i, Object.assign(document.createElement('span'), { className: 'truncate', textContent: label }));
    return a;
};

const hours = (h) => `${h.toFixed(1)} h`;

/** The UTC hour slots of the summary, filed by the browser's own day, hour and weekday (Monday first). */
function local(slots) {
    const blank = (n, key) => Array.from({ length: n }, (_, i) => ({ [key]: i, hours: 0, plays: 0 }));
    const days = new Map();
    const byHour = blank(24, 'hour');
    const byWeekday = blank(7, 'weekday');
    const pad = (n) => String(n).padStart(2, '0');
    for (const slot of slots) {
        const at = new Date(slot.at * 1000);
        const date = `${at.getFullYear()}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}`;
        if (!days.has(date)) days.set(date, { date, hours: 0, plays: 0 });
        for (const row of [days.get(date), byHour[at.getHours()], byWeekday[(at.getDay() + 6) % 7]]) {
            row.hours += slot.seconds / 3600;
            row.plays += slot.plays;
        }
    }
    return { days: [...days.values()].sort((a, b) => a.date.localeCompare(b.date)), hours: byHour, weekdays: byWeekday };
}

function bars(rows, plays) {
    const max = Math.max(0, ...rows.map((r) => r.hours));
    const list = tag('div');
    for (const r of rows) {
        const line = tag('div', 'flex items-center gap-3 py-1 text-sm');
        const track = tag('div', 'flex-1 rounded-full bg-raised');
        const fill = tag('div', 'h-2 rounded-full bg-accent');
        fill.style.width = `${max ? (r.hours / max) * 100 : 0}%`;
        track.append(fill);
        line.append(tag('span', 'w-32 shrink-0 truncate', r.label), track, tag('span', 'w-28 shrink-0 text-right text-muted', `${hours(r.hours)} · ${plays(r.plays)}`));
        list.append(line);
    }
    return list;
}

function table(head, rows) {
    const t = tag('table', 'w-full text-left text-sm');
    const row = (cells, name, cls) => {
        const tr = tag('tr', 'border-b border-line');
        cells.forEach((c) => tr.append(tag(name, cls, String(c))));
        return tr;
    };
    t.append(row(head, 'th', 'px-3 py-2 font-medium text-muted'), ...rows.map((r) => row(r, 'td', 'px-3 py-2')));
    const wrap = tag('div', 'overflow-x-auto');
    wrap.append(t);
    return wrap;
}

function select(options, value, onchange) {
    const sel = tag('select');
    for (const [v, label] of options) {
        const o = tag('option', '', label);
        o.value = String(v);
        o.selected = String(v) === String(value);
        sel.append(o);
    }
    sel.onchange = () => onchange(sel.value);
    return sel;
}

function field(label, control) {
    const el = tag('label', 'form-field', label);
    el.append(control);
    return el;
}

function section(host, title, rows, node) {
    const card = tag('section', 'dashboard-card mt-6');
    card.append(tag('h2', 'section-title', host.t(title)), rows.length ? node : tag('p', 'text-muted', host.t('empty')));
    return card;
}

function page(host, s, h, state, reload) {
    const t = (key) => host.t(key);
    const minutes = (sec) => `${Math.round(sec / 60)} ${t('minutes')}`;
    const plays = (n) => `${n} ${t(n > 1 ? 'playMany' : 'play')}`;
    const when = (ms) => host.date(ms, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
    const name = (p) => (p.series ? `${p.series} · ${p.name}` : p.name);
    const { days, hours: byHour, weekdays } = local(s.slots);
    const root = tag('div');
    const filters = tag('div', 'form-grid');
    filters.append(field(t('period'), select(DAYS.map((d) => [d, `${d} ${t('days')}`]), state.days, (v) => reload(Number(v), state.user))), field(t('user'), select([['', t('allUsers')], ...s.users.map((u) => [u.id, u.name])], state.user, (v) => reload(state.days, v))));
    const total = tag('div', 'dashboard-card mt-6 font-semibold', `${t('total')}: ${hours(s.total.hours)} · ${plays(s.total.plays)}`);
    root.append(
        tag('h1', 'section-title', t('title')),
        filters,
        total,
        section(host, 'byUser', s.users, bars(s.users.map((u) => ({ label: u.name, hours: u.hours, plays: u.plays })), plays)),
        section(host, 'topItems', s.items, table(['', t('hours'), t('plays')], s.items.map((i) => [i.series ? `${i.series} · ${i.name}` : i.name, hours(i.hours), i.plays]))),
        section(host, 'byDay', days, bars(days.map((d) => ({ label: d.date, hours: d.hours, plays: d.plays })), plays)),
        section(host, 'byHour', byHour, bars(byHour.map((d) => ({ label: `${d.hour}h`, hours: d.hours, plays: d.plays })), plays)),
        section(host, 'byWeekday', weekdays, bars(weekdays.map((d) => ({ label: t(WEEK[d.weekday]), hours: d.hours, plays: d.plays })), plays)),
        section(host, 'byKind', s.kinds, bars(s.kinds.map((k) => ({ label: k.kind, hours: k.hours, plays: k.plays })), plays)),
        section(host, 'byClient', s.clients, bars(s.clients.map((c) => ({ label: c.client || '-', hours: c.hours, plays: c.plays })), plays)),
        section(
            host,
            'history',
            h,
            table(
                [t('when'), t('user'), t('item'), t('client'), t('device'), t('duration')],
                h.map((p) => [when(p.started_at * 1000), p.user_name, name(p), p.client, p.device, minutes(p.seconds)]),
            ),
        ),
    );
    return root;
}

export default function (host) {
    host.slot('admin.links', (el) => {
        const link = navLink('/web/extensions/playback-stats/', 'insights', host.t('title'));
        el.append(link);
        return () => link.remove();
    });
    host.page((el) => {
        const box = tag('div', 'mx-auto max-w-5xl px-4 py-6');
        refill(el, box);
        const show = (node) => refill(box, node);
        const reload = (days, user) => {
            const query = `days=${days}${user ? `&user=${encodeURIComponent(user)}` : ''}`;
            const get = (path) => host.fetch(path).catch(() => ({ ok: false, status: 0 }));
            Promise.all([get(`/summary?days=${days}`), get(`/history?${query}`)]).then(async ([sr, hr]) => {
                if (sr.status === 403) return show(tag('p', 'empty', host.t('forbidden')));
                if (!sr.ok || !hr.ok) return show(tag('p', 'empty', host.t('failed')));
                const [s, h] = await Promise.all([sr.json(), hr.json()]);
                show(page(host, s, h, { days, user }, reload));
            }).catch(() => show(tag('p', 'empty', host.t('failed'))));
        };
        reload(30, '');
    });
}
