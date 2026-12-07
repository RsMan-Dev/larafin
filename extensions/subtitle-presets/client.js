// A preset overrides the subtitle settings of the profile: `html video::cue` outweighs the player's `video::cue`.
const KEY = 'larafin.subtitlePreset';
const OUTLINE = '1px 1px 0 #000, -1px -1px 0 #000, 1px -1px 0 #000, -1px 1px 0 #000, 0 0 4px #000';
const PRESETS = {
    none: { label: 'Réglages du profil', css: '' },
    outline: { label: 'Blanc contouré', css: `color:#fff;background:transparent;text-shadow:${OUTLINE}` },
    yellow: { label: 'Jaune contouré', css: `color:#ffd84a;background:transparent;text-shadow:${OUTLINE}` },
    box: { label: 'Bandeau sombre', css: 'color:#fff;background:rgb(0 0 0 / 0.75);text-shadow:none' },
    soft: { label: 'Ombre douce', css: 'color:#f4f4f4;background:transparent;text-shadow:0 2px 6px rgb(0 0 0 / 0.9)' },
    large: { label: 'Grand contouré', css: `color:#fff;background:transparent;font-size:2.1rem;text-shadow:${OUTLINE}` },
};
const names = Object.keys(PRESETS);
const listeners = new Set();
let current = PRESETS[localStorage.getItem(KEY)] ? localStorage.getItem(KEY) : 'none';

function choose(name) {
    current = name;
    localStorage.setItem(KEY, name);
    listeners.forEach((f) => f());
}

const rule = () => (PRESETS[current].css ? `html video::cue{${PRESETS[current].css}}` : '');

export default function (host) {
    host.slot('settings.sections', (el) => {
        const field = document.createElement('label');
        field.className = 'subtitle-presets';
        const select = document.createElement('select');
        select.append(...names.map((n) => new Option(PRESETS[n].label, n)));
        select.value = current;
        select.onchange = () => choose(select.value);
        field.append(Object.assign(document.createElement('span'), { textContent: 'Style des sous-titres' }), select);
        el.append(field);
        const sync = () => (select.value = current);
        listeners.add(sync);
        return () => (listeners.delete(sync), field.remove());
    });

    host.slot('player.overlay', (el) => {
        const style = document.createElement('style');
        const toast = Object.assign(document.createElement('div'), { className: 'subtitle-presets-toast' });
        const draw = () => (style.textContent = rule());
        let timer;
        const key = (e) => {
            if (e.key !== 'c' || e.ctrlKey || e.metaKey || e.altKey || /INPUT|SELECT|TEXTAREA/.test(e.target?.tagName)) return;
            choose(names[(names.indexOf(current) + 1) % names.length]);
            toast.textContent = PRESETS[current].label;
            toast.hidden = false;
            clearTimeout(timer);
            timer = setTimeout(() => (toast.hidden = true), 1500);
        };
        toast.hidden = true;
        draw();
        listeners.add(draw);
        document.addEventListener('keydown', key);
        el.append(style, toast);
        return () => {
            listeners.delete(draw);
            document.removeEventListener('keydown', key);
            clearTimeout(timer);
            style.remove();
            toast.remove();
        };
    });
}
