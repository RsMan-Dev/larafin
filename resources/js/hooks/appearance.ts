import { localPref } from '../lib/prefs';

/** The TV layout, chosen in the display preferences or, in auto, on a TV browser as jellyfin-web detects it. */
export const isTv = (): boolean => {
    const layout = localPref('layout', 'auto');
    return layout === 'tv' || ((layout === 'auto' || layout === 'experimental') && /\btv\b|tizen|web0s|webos|smart-?tv|xbox|\baft[a-z]/i.test(navigator.userAgent));
};

const PALETTES = ['appletv', 'blueradiance', 'dark', 'light', 'purplehaze', 'wmc'];
let current = '';

const layoutOf = (): string => {
    const pref = localPref('layout', 'auto');
    if (pref === 'desktop' || pref === 'mobile' || pref === 'tv') return pref;
    if (isTv()) return 'tv';
    return /Mobi|Android/i.test(navigator.userAgent) || window.innerWidth < 640 ? 'mobile' : 'desktop';
};

const paletteOf = (component: string): string => {
    const name = localPref(component.startsWith('Admin/') ? 'dashboardTheme' : 'appTheme', 'dark');
    return PALETTES.includes(name) ? name : 'dark';
};

/** Sets the layout and palette attributes on <html>; called on every Inertia page render. */
export function applyAppearance(component: string): void {
    current = component;
    document.documentElement.dataset.layout = layoutOf();
    document.documentElement.dataset.palette = paletteOf(component);
}

// Other tabs and the preferences page change the settings without a reload.
window.addEventListener('storage', () => applyAppearance(current));
window.addEventListener('larafin:pref', () => applyAppearance(current));
