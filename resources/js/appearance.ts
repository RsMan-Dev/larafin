import { localPref } from './components/organisms/Preferences/fields';
import { isTv } from './nav';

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

/** Hides the pointer after 5 s without movement; never on mobile, where there is no pointer. */
export function watchMouseIdle(): void {
    let timer = 0;
    const wake = () => {
        document.body.classList.remove('mouse-idle', 'mouse-idle-tv');
        clearTimeout(timer);
        timer = window.setTimeout(() => {
            const layout = document.documentElement.dataset.layout;
            if (layout === 'mobile') return;
            document.body.classList.add('mouse-idle');
            if (layout === 'tv') document.body.classList.add('mouse-idle-tv');
        }, 5000);
    };
    window.addEventListener('pointermove', wake, { passive: true });
    window.addEventListener('mousemove', wake, { passive: true });
    wake();
}

// Other tabs and the preferences page change the settings without a reload.
window.addEventListener('storage', () => applyAppearance(current));
window.addEventListener('larafin:pref', () => applyAppearance(current));
