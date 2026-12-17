import { lazy } from 'solid-js';

// Each section loads on its own; its nav link preloads it on intent (Menu.tsx).
export const SECTION_PAGES = {
    profile: lazy(() => import('./Profile')),
    display: lazy(() => import('./Display')),
    home: lazy(() => import('./HomeSections')),
    playback: lazy(() => import('./Playback')),
    subtitles: lazy(() => import('./Subtitles')),
    controls: lazy(() => import('./Controls')),
    quickconnect: lazy(() => import('./QuickConnect')),
};
