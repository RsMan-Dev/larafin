import { router } from '../lib/inertia';

// Loaded on TVs only: remote and gamepad codes become the arrow and Enter keys the navigation handles.
// Gamepad codes, mapped to the keys the navigation already handles.
const ALIAS: Record<number, string> = {
    195: 'Enter',
    196: 'Escape',
    203: 'ArrowLeft',
    204: 'ArrowUp',
    205: 'ArrowRight',
    206: 'ArrowDown',
    211: 'ArrowLeft',
    212: 'ArrowUp',
    213: 'ArrowRight',
    214: 'ArrowDown',
};

addEventListener('keydown', (e: KeyboardEvent) => {
    // The player reads its own keys, but webOS Back reaches it only as Escape.
    if (e.defaultPrevented || (location.pathname.endsWith('/play') && e.keyCode !== 461)) return;
    const key = ALIAS[e.keyCode];
    // webOS Back is Escape: it closes an open menu or dialog first, then leaves the page.
    if (e.keyCode === 461) (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    else if (e.key === 'Find') void router.visit('/web/search');
    else if (e.key === 'BrowserHome') void router.visit('/web');
    else if (key === 'Enter') (document.activeElement as HTMLElement | null)?.click();
    else if (key) (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
    else return;
    e.preventDefault();
});
