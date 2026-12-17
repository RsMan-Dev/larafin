import { localKey, localPref } from '../lib/prefs';

// Every card asks, many times: the answer is kept until the user or the layout setting changes.
let tv: { key: string; is: boolean } | null = null;

/** The TV layout, chosen in the display preferences or, in auto, on a TV browser as jellyfin-web detects it. */
export const isTv = (): boolean => {
    const key = localKey('layout');
    if (tv?.key === key) return tv.is;
    const layout = localPref('layout', 'auto');
    tv = { key, is: layout === 'tv' || ((layout === 'auto' || layout === 'experimental') && /\btv\b|tizen|web0s|webos|smart-?tv|xbox|\baft[a-z]/i.test(navigator.userAgent)) };
    return tv.is;
};

const PALETTES = ['appletv', 'blueradiance', 'dark', 'light', 'purplehaze', 'wmc'];
let current = '';

const layoutOf = (): string => {
    const pref = localPref('layout', 'auto');
    if (pref === 'desktop' || pref === 'mobile' || pref === 'tv') return pref;
    if (isTv()) return 'tv';
    return /Mobi|Android/i.test(navigator.userAgent) || window.innerWidth < 640 ? 'mobile' : 'desktop';
};

/** Sets the layout and palette attributes on <html>; called on every Inertia page render. */
export function applyAppearance(component: string): void {
    current = component;
    document.documentElement.dataset.layout = layoutOf();
    // the dither tile is drawn one texel per screen pixel: scaled up, it would blur into blobs too faint to hide the steps
    document.documentElement.style.setProperty('--dpr', String(window.devicePixelRatio || 1));
    const name = localPref(component.startsWith('Admin/') ? 'dashboardTheme' : 'appTheme', 'dark');
    document.documentElement.dataset.palette = PALETTES.includes(name) ? name : 'dark';
}

// Other tabs and the preferences page change the settings without a reload.
window.addEventListener('storage', () => ((tv = null), applyAppearance(current)));
window.addEventListener('larafin:pref', () => ((tv = null), applyAppearance(current)));
