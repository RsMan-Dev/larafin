import { imageUrl } from '../lib/items';
import { player, type PlayerState } from '../player/controller';

const TICKS = 10_000_000;
let shown: string | undefined;

// Runs on every time update, so the metadata is rebuilt only when the track changes.
function sync(s: PlayerState) {
    const ms = navigator.mediaSession;
    const song = player.current();
    ms.playbackState = s.paused ? 'paused' : 'playing';
    if (song?.Id === shown) return;
    shown = song?.Id;
    if (!song) return void (ms.metadata = null);
    const src = imageUrl(song, 'Primary', 512);
    ms.metadata = new MediaMetadata({
        title: song.Name,
        artist: (song.Artists as string[] | undefined)?.join(', '),
        album: song.Album as string | undefined,
        artwork: src ? [{ src, sizes: '512x512' }] : [],
    });
}

const at = (ticks: number) => player.seek(Math.max(0, ticks));

const actions: Record<string, MediaSessionActionHandler> = {
    play: () => player.unpause(),
    pause: () => player.pause(),
    stop: () => player.stop(),
    previoustrack: () => player.previous(),
    nexttrack: () => player.next(),
    seekto: (d) => at((d.seekTime ?? 0) * TICKS),
    seekbackward: () => at(player.state.positionTicks - 10 * TICKS),
    seekforward: () => at(player.state.positionTicks + 30 * TICKS),
};

/** Feeds the system media panel (lock screen, headset buttons) from the audio queue; no-op without the API. */
export function installMediaSession(): void {
    if (!('mediaSession' in navigator)) return;
    for (const [action, handler] of Object.entries(actions)) {
        // An older browser throws on an action it does not know (`stop`, `seekto`): the others still bind.
        try {
            navigator.mediaSession.setActionHandler(action as MediaSessionAction, handler);
        } catch {
            /* unsupported action */
        }
    }
    player.subscribe(sync);
    sync(player.state);
}
