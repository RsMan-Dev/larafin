import { router } from 'inertia-adapter-solid';
import { player } from './components/organisms/Player/controller';
import { isTv } from './nav';

// Seek steps in ticks (10 000 000 per second), as components/Player/remote.ts.
const BACK = 100_000_000;
const FORWARD = 300_000_000;

let lastStop = 0;
const stop = () => {
    // Remotes repeat the stop key: jellyfin-web ignores a second stop within a second.
    if (Date.now() - lastStop < 1000) return;
    lastStop = Date.now();
    player.stop();
};

const MEDIA: Record<string, () => void> = {
    MediaPlay: () => player.unpause(),
    Pause: () => player.pause(),
    MediaPlayPause: () => player.togglePause(),
    MediaStop: stop,
    MediaRewind: () => player.seek(Math.max(0, player.state.positionTicks - BACK)),
    MediaFastForward: () => player.seek(player.state.positionTicks + FORWARD),
    MediaTrackPrevious: () => player.previous(),
    MediaTrackNext: () => player.next(),
};

// Remote control key codes (TV browsers send no usable `key`).
const MEDIA_CODES: Record<number, string> = {
    415: 'MediaPlay',
    19: 'Pause',
    10252: 'MediaPlayPause',
    413: 'MediaStop',
    412: 'MediaRewind',
    417: 'MediaFastForward',
    10232: 'MediaTrackPrevious',
    10233: 'MediaTrackNext',
};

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

/** Runs the action of a key; returns false when the key is not ours. */
function handle(e: KeyboardEvent): boolean {
    const name = MEDIA[e.key] ? e.key : MEDIA_CODES[e.keyCode];
    if (name) {
        // Chrome 61 has no mediaSession: there the page owns the media keys; elsewhere the OS player does.
        if (!player.state.itemId || (!isTv() && 'mediaSession' in navigator)) return false;
        MEDIA[name]();
        return true;
    }
    if (e.key === 'Find') void router.visit('/web/search');
    else if (e.key === 'BrowserHome') void router.visit('/web');
    else if (ALIAS[e.keyCode] && isTv()) {
        if (ALIAS[e.keyCode] === 'Enter') (document.activeElement as HTMLElement | null)?.click();
        else (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key: ALIAS[e.keyCode], bubbles: true }));
    } else return false;
    return true;
}

/** Remote, media and gamepad keys; one window listener, the player page keeps its own keys. */
export function installKeys(): void {
    window.addEventListener('keydown', (e: KeyboardEvent) => {
        if (e.defaultPrevented || e.ctrlKey || e.altKey || e.metaKey || location.pathname.endsWith('/play')) return;
        if (handle(e)) e.preventDefault();
    });
}
