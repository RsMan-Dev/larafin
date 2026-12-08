import { Link } from '../lib/inertia';
import { For, Show, createMemo, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import { imageUrl } from '../lib/items';
import AppShell from '../components/templates/AppShell';
import Icon from '../components/atoms/Icon';
import { addToPlaylist } from '../components/organisms/ItemMenu/AddTo';
import { clock } from '../lib/time';
import { t } from '../lib/i18n';
import { player } from '../player/controller';
import { keyHandler } from '../player/keys';
import { nowPlaying } from '../player/nowplaying';
import QueueList from '../components/organisms/Player/QueueList';
import { sendCommand, target } from '../player/target';
import Tracks from '../components/organisms/Player/Tracks';
import type { Item } from '../api/types.gen';

// Music and album fields that Item does not declare.
type Music = Item & { Album?: string; AlbumId?: string; ArtistItems?: { Id: string; Name: string }[] };

// Seek steps in ticks (10 000 000 per second), as player/remote.ts and player/keys.ts.
const BACK = 100_000_000;
const FORWARD = 300_000_000;
// Arrow keys on the seek bar: left/right 10 s, down/up 30 s.
const STEP: Record<string, number> = { ArrowLeft: -BACK, ArrowRight: BACK, ArrowDown: -FORWARD, ArrowUp: FORWARD };

const link = 'focusable hover:text-accent';

function Btn(props: { icon: string; label: string; active?: boolean; onClick: () => void }) {
    return (
        <button
            type="button"
            data-nav
            aria-label={props.label}
            title={props.label}
            class={`icon big ${props.active ? 'text-accent' : ''}`}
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

    const seek = (ticks: number) => player.seek(Math.max(0, Math.min(ticks, np().runtimeTicks || Infinity)));
    onMount(() => {
        // Space toggles playback unless a button or an input has the focus (keyHandler skips those).
        makeEventListener(window, 'keydown', keyHandler(() => ({ ' ': () => item() && player.togglePause() }), () => undefined));
    });

    return (
        <AppShell title={t('player.controls.nowPlaying')} back>
            <Show
                when={item() || target()}
                fallback={<p class="empty">{t('player.queue.nothing')}</p>}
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
                            aria-label={t('player.controls.position')}
                            min="0"
                            max={np().runtimeTicks}
                            value={np().positionTicks}
                            disabled={!np().canSeek}
                            data-nav
                            onKeyDown={(e) => {
                                const step = STEP[e.key];
                                if (!step) return;
                                e.preventDefault();
                                seek(np().positionTicks + step);
                            }}
                            onChange={(e) => seek(Number(e.currentTarget.value))}
                        />
                        <span>{clock(np().runtimeTicks / 1e7)}</span>
                    </div>

                    <div class="flex flex-wrap items-center justify-center space-x-2">
                        <Btn icon="shuffle" label={t('player.controls.shuffle')} active={np().shuffled} onClick={() => player.toggleShuffle()} />
                        <Btn icon="skip_previous" label={t('common.previous')} onClick={() => player.previous()} />
                        <Btn icon="replay_10" label={t('player.controls.rewind')} onClick={() => seek(np().positionTicks - BACK)} />
                        <Btn icon={np().paused ? 'play_arrow' : 'pause'} label={np().paused ? t('player.controls.play') : t('player.controls.pause')} onClick={() => player.togglePause()} />
                        <Btn icon="forward_30" label={t('player.controls.forward')} onClick={() => seek(np().positionTicks + FORWARD)} />
                        <Btn icon="skip_next" label={t('common.next')} onClick={() => player.next()} />
                        <Btn icon="stop" label={t('player.controls.stop')} onClick={() => player.stop()} />
                        <Btn icon={np().repeat === 'one' ? 'repeat_one' : 'repeat'} label={t('player.queue.repeat')} active={np().repeat !== 'none'} onClick={() => player.cycleRepeat()} />
                    </div>

                    <div class="flex flex-wrap items-center justify-center space-x-2">
                        {(!target() || cmds().includes('Mute')) && (
                            <Btn icon={np().muted ? 'volume_off' : 'volume_up'} label={np().muted ? t('player.queue.unmute') : t('player.queue.mute')} onClick={() => player.setMuted(!np().muted)} />
                        )}
                        {(!target() || cmds().includes('SetVolume')) && (
                            <input
                                type="range"
                                min="0"
                                max="100"
                                class="w-32"
                                aria-label={t('player.controls.volume')}
                                value={np().volume ?? 0}
                                onChange={(e) => player.setVolume(Number(e.currentTarget.value) / 100)}
                            />
                        )}
                        <Tracks kind="Audio" />
                        <Tracks kind="Subtitle" />
                        {!!target() && cmds().includes('ToggleFullscreen') && item()?.MediaType === 'Video' && (
                            <Btn icon="fullscreen" label={t('player.controls.fullscreen')} onClick={() => void sendCommand('ToggleFullscreen')} />
                        )}
                        {item()?.MediaType === 'Audio' && (
                            <Link href="/web/lyrics" class="btn icon big max-sm:hidden" aria-label={t('player.controls.lyrics')} title={t('player.controls.lyrics')} data-nav>
                                <Icon name="lyrics" size={24} />
                            </Link>
                        )}
                        {np().queue.length > 0 && (
                            <Btn icon="playlist_add" label={t('player.queue.saveAsPlaylist')} onClick={() => void addToPlaylist(np().queue)} />
                        )}
                    </div>

                    <section class="surface">
                        <QueueList />
                    </section>
                </div>
            </Show>
        </AppShell>
    );
}
