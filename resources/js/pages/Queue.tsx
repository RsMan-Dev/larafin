import { Link } from 'inertia-adapter-solid';
import { For, Show, createMemo, onCleanup, onMount } from 'solid-js';
import { imageUrl } from '../api';
import AppShell from '../components/AppShell';
import Icon from '../components/Icon';
import { addToPlaylist } from '../components/ItemMenu/AddTo';
import { clock } from '../components/Player/Osd';
import { player } from '../components/Player/controller';
import { keyHandler } from '../components/Player/keys';
import { nowPlaying } from '../components/Player/nowplaying';
import QueueList from '../components/Player/QueueList';
import { sendCommand, target } from '../components/Player/target';
import Tracks from '../components/Player/Tracks';
import type { BaseItem } from '../types';

// Music and album fields that BaseItem does not declare.
type Music = BaseItem & { Album?: string; AlbumId?: string; ArtistItems?: { Id: string; Name: string }[] };

// Seek steps in ticks (10 000 000 per second), as components/Player/remote.ts and keys.ts.
const BACK = 100_000_000;
const FORWARD = 300_000_000;
// Arrow keys on the seek bar: left/right 10 s, down/up 30 s.
const STEP: Record<string, number> = { ArrowLeft: -BACK, ArrowRight: BACK, ArrowDown: -FORWARD, ArrowUp: FORWARD };

const button = 'focusable grid h-12 w-12 max-sm:h-10 max-sm:w-10 shrink-0 place-items-center rounded-full hover:bg-white/10';
const link = 'focusable hover:text-accent';

function Btn(props: { icon: string; label: string; active?: boolean; onClick: () => void }) {
    return (
        <button
            type="button"
            data-nav
            aria-label={props.label}
            title={props.label}
            class={`${button} ${props.active ? 'text-accent' : ''}`}
            onClick={props.onClick}
        >
            <Icon name={props.icon} size={24} />
        </button>
    );
}

/** Now playing page: controls, seek bar and queue of the local player or of the remote target. */
export default function Queue() {
    const np = createMemo(() => nowPlaying());
    const item = () => np().item as Music | undefined;
    const cmds = () => target()?.supportedCommands ?? [];
    // A remote target only gets the volume and mute controls it can act on; the local player always has them.
    const canVolume = () => !target() || cmds().includes('SetVolume');
    const canMute = () => !target() || cmds().includes('Mute');
    const canFullscreen = () => !!target() && cmds().includes('ToggleFullscreen') && item()?.MediaType === 'Video';

    const seek = (ticks: number) => player.seek(Math.max(0, Math.min(ticks, np().runtimeTicks || Infinity)));
    const nudge = (e: KeyboardEvent) => {
        const step = STEP[e.key];
        if (!step) return;
        e.preventDefault();
        seek(np().positionTicks + step);
    };

    onMount(() => {
        // Space toggles playback unless a button or an input has the focus (keyHandler skips those).
        const onKey = keyHandler(() => ({ ' ': () => item() && player.togglePause() }), () => undefined);
        window.addEventListener('keydown', onKey);
        onCleanup(() => window.removeEventListener('keydown', onKey));
    });

    return (
        <AppShell title="Lecture en cours" back>
            <Show
                when={item() || target()}
                fallback={<p class="mx-auto mt-24 max-w-md text-center text-lg text-muted">Rien n'est en cours de lecture</p>}
            >
                <div class="mx-auto max-w-2xl space-y-6 p-6">
                    <Show when={item()}>
                        {(song) => (
                            <header class="flex items-center space-x-6">
                                <Show when={imageUrl(song(), 'Primary', 400)}>
                                    {(src) => <img src={src()} alt="" class="h-40 w-40 shrink-0 rounded object-cover" />}
                                </Show>
                                <div class="min-w-0">
                                    <h1 class="truncate text-2xl font-semibold">{song().Name}</h1>
                                    <p class="text-sm text-muted">
                                        <Show when={song().AlbumId && song().Album}>
                                            <Link href={`/web/items/${song().AlbumId}`} class={link} data-nav>{song().Album}</Link>
                                        </Show>
                                        <For each={song().ArtistItems ?? []}>
                                            {(a) => (
                                                <>
                                                    <span class="mx-1">·</span>
                                                    <Link href={`/web/items/${a.Id}`} class={link} data-nav>{a.Name}</Link>
                                                </>
                                            )}
                                        </For>
                                    </p>
                                </div>
                            </header>
                        )}
                    </Show>

                    <div class="flex items-center space-x-3 text-xs text-muted">
                        <span>{clock(np().positionTicks / 1e7)}</span>
                        <input
                            type="range"
                            class="flex-1"
                            aria-label="Position"
                            min="0"
                            max={np().runtimeTicks}
                            value={np().positionTicks}
                            disabled={!np().canSeek}
                            data-nav
                            onKeyDown={nudge}
                            onChange={(e) => seek(Number(e.currentTarget.value))}
                        />
                        <span>{clock(np().runtimeTicks / 1e7)}</span>
                    </div>

                    <div class="flex flex-wrap items-center justify-center gap-2">
                        <Btn icon="shuffle" label="Aléatoire" active={np().shuffled} onClick={() => player.toggleShuffle()} />
                        <Btn icon="skip_previous" label="Précédent" onClick={() => player.previous()} />
                        <Btn icon="replay_10" label="Reculer de 10 secondes" onClick={() => seek(np().positionTicks - BACK)} />
                        <Btn icon={np().paused ? 'play_arrow' : 'pause'} label={np().paused ? 'Lecture' : 'Pause'} onClick={() => player.togglePause()} />
                        <Btn icon="forward_30" label="Avancer de 30 secondes" onClick={() => seek(np().positionTicks + FORWARD)} />
                        <Btn icon="skip_next" label="Suivant" onClick={() => player.next()} />
                        <Btn icon="stop" label="Arrêter" onClick={() => player.stop()} />
                        <Btn icon={np().repeat === 'one' ? 'repeat_one' : 'repeat'} label="Répétition" active={np().repeat !== 'none'} onClick={() => player.cycleRepeat()} />
                    </div>

                    <div class="flex flex-wrap items-center justify-center gap-2">
                        <Show when={canMute()}>
                            <Btn icon={np().muted ? 'volume_off' : 'volume_up'} label={np().muted ? 'Réactiver le son' : 'Muet'} onClick={() => player.setMuted(!np().muted)} />
                        </Show>
                        <Show when={canVolume()}>
                            <input
                                type="range"
                                min="0"
                                max="100"
                                class="w-32"
                                aria-label="Volume"
                                value={np().volume ?? 0}
                                onChange={(e) => player.setVolume(Number(e.currentTarget.value) / 100)}
                            />
                        </Show>
                        <Tracks kind="Audio" />
                        <Tracks kind="Subtitle" />
                        <Show when={canFullscreen()}>
                            <Btn icon="fullscreen" label="Plein écran" onClick={() => void sendCommand('ToggleFullscreen')} />
                        </Show>
                        <Show when={item()?.MediaType === 'Audio'}>
                            <Link href="/web/lyrics" class={`${button} max-sm:hidden`} aria-label="Paroles" title="Paroles" data-nav>
                                <Icon name="lyrics" size={24} />
                            </Link>
                        </Show>
                        <Show when={np().queue.length}>
                            <Btn icon="playlist_add" label="Enregistrer comme liste" onClick={() => void addToPlaylist(np().queue)} />
                        </Show>
                    </div>

                    <section class="rounded bg-panel">
                        <QueueList />
                    </section>
                </div>
            </Show>
        </AppShell>
    );
}
