// Sleep timer in the player's controls: the playback fades out and pauses after a chosen time, or at the end of the video.
const MINUTES = [15, 30, 45, 60, 90];
const FADE = 10000; // ms of fade before the pause
const TICK = 15000; // ms between two refreshes of the badge
const drawn = new Set(); // badge painters of the buttons drawn
let timer = null; // { choice, at } for a delay (at: deadline in ms), { choice: 'end' } for the end of the video
let due = 0; // timeout of the deadline
let ticker = 0; // refreshes the badge while a delay runs
let fade = 0; // interval of the fade under way
let held = null; // { video, volume } while the volume is turned down, to restore
let vid = null; // the video drawn last
let t = () => '';

// Module-level: the timer outlives the slot, which is drawn again for each item.
function restore() {
    clearInterval(fade);
    if (held) held.video.volume = held.volume;
    held = null;
}

function stop() {
    clearTimeout(due);
    clearInterval(ticker);
    restore();
    timer = null;
    paint();
}

function fadeOut(video) {
    restore();
    const volume = video.volume;
    held = { video, volume };
    const started = Date.now();
    fade = setInterval(() => {
        const left = Math.max(0, 1 - (Date.now() - started) / FADE);
        video.volume = volume * left;
        if (!left) {
            video.pause();
            stop();
        }
    }, 100);
}

// Fades over the last 10 s and pauses 1 s before the end, so the next episode does not start.
function onTime() {
    const v = vid;
    if (!timer || timer.choice !== 'end' || !v || !isFinite(v.duration)) return;
    const left = v.duration - v.currentTime;
    if (left <= 1) {
        v.pause();
        stop();
        return;
    }
    if (!held) held = { video: v, volume: v.volume };
    v.volume = held.volume * Math.min(1, (left - 1) / (FADE / 1000));
}

// A new source ends the "end of this video" timer: it was for the video that is gone.
function onLoad() {
    if (timer && timer.choice === 'end') stop();
}

function set(choice) {
    stop();
    if (!choice) return;
    timer = { choice };
    if (choice !== 'end') {
        timer.at = Date.now() + choice * 60000;
        due = setTimeout(() => (vid ? fadeOut(vid) : stop()), choice * 60000);
        ticker = setInterval(paint, TICK);
    }
    paint();
}

function label() {
    if (!timer) return '';
    return timer.choice === 'end' ? t('atEnd') : String(Math.max(1, Math.ceil((timer.at - Date.now()) / 60000)));
}

function paint() {
    const s = label();
    drawn.forEach((show) => show(s));
}

export default function (host) {
    t = host.t;
    host.slot('player.controls', (el, ctx) => {
        const video = ctx && ctx.video ? ctx.video() : undefined;
        vid = video || null;
        const wrap = document.createElement('div');
        wrap.className = 'sleep-timer-wrap';
        const button = document.createElement('button');
        button.type = 'button';
        button.className = 'icon big sleep-timer-button';
        button.dataset.nav = '';
        button.setAttribute('aria-label', t('label'));
        button.setAttribute('aria-haspopup', 'menu');
        button.setAttribute('aria-expanded', 'false');
        const icon = document.createElement('span');
        icon.className = 'material-icons';
        icon.setAttribute('aria-hidden', 'true');
        icon.textContent = 'bedtime';
        const badge = document.createElement('span');
        badge.className = 'sleep-timer-badge';
        badge.setAttribute('aria-hidden', 'true');
        const show = (s) => {
            badge.textContent = s;
            badge.hidden = !s;
        };
        show(label());
        drawn.add(show);
        const menu = document.createElement('div');
        menu.className = 'sleep-timer-menu';
        menu.setAttribute('role', 'menu');
        menu.hidden = true;
        const choices = [0].concat(MINUTES, ['end']);
        const items = choices.map((choice) => {
            const item = document.createElement('button');
            item.type = 'button';
            item.className = 'sleep-timer-item';
            item.dataset.nav = '';
            item.setAttribute('role', 'menuitemradio');
            item.textContent = choice === 0 ? t('off') : choice === 'end' ? t('end') : t('minutes', { count: choice });
            item.addEventListener('click', () => {
                set(choice);
                closeMenu(true);
            });
            menu.append(item);
            return item;
        });
        button.append(icon, badge);
        wrap.append(button, menu);
        el.append(wrap);

        let open = false;
        const outside = (e) => {
            if (!wrap.contains(e.target)) closeMenu(false);
        };
        // Whatever holds the focus: Escape closes this menu alone, not the player behind it.
        const escape = (e) => {
            if (e.key !== 'Escape') return;
            // controls hidden by the player (visibility) with the menu open: close it, Escape goes on to the player
            if (getComputedStyle(wrap).visibility === 'hidden') return closeMenu(false);
            e.stopPropagation();
            closeMenu(true);
        };
        function closeMenu(focus) {
            if (!open) return;
            open = false;
            menu.hidden = true;
            button.setAttribute('aria-expanded', 'false');
            document.removeEventListener('pointerdown', outside, true);
            document.removeEventListener('keydown', escape);
            if (focus) button.focus();
        }
        function openMenu() {
            if (ctx && ctx.closeMenus) ctx.closeMenus();
            choices.forEach((choice, i) => items[i].setAttribute('aria-checked', String(timer ? timer.choice === choice : choice === 0)));
            menu.hidden = false;
            open = true;
            button.setAttribute('aria-expanded', 'true');
            document.addEventListener('pointerdown', outside, true);
            document.addEventListener('keydown', escape);
            (items.find((item) => item.getAttribute('aria-checked') === 'true') || items[0]).focus();
        }
        button.addEventListener('click', () => (open ? closeMenu(false) : openMenu()));
        wrap.addEventListener('keydown', (e) => {
            if (!open) return;
            const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[e.key];
            if (!step) return;
            e.preventDefault();
            const n = items.length;
            const i = items.indexOf(document.activeElement);
            items[i < 0 ? (step > 0 ? 0 : n - 1) : (i + step + n) % n].focus();
        });
        if (video) {
            video.addEventListener('timeupdate', onTime);
            video.addEventListener('loadstart', onLoad);
        }
        return () => {
            document.removeEventListener('pointerdown', outside, true);
            document.removeEventListener('keydown', escape);
            if (video) {
                video.removeEventListener('timeupdate', onTime);
                video.removeEventListener('loadstart', onLoad);
            }
            drawn.delete(show);
            wrap.remove();
        };
    });
}
