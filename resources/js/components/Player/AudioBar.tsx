import { Link } from 'inertia-adapter-solid';
import { Show, createMemo, createSignal } from 'solid-js';
import { imageUrl } from '../../api';
import Icon from '../Icon';
import { openItemMenu } from '../ItemMenu';
import { clock } from './Osd';
import LyricsView from './LyricsView';
import QueueList from './QueueList';
import { player } from './controller';
import { nowPlaying } from './nowplaying';
import { connectRemote } from './remote';

type Panel = 'queue' | 'lyrics' | null;

const button = 'focusable grid h-10 w-10 shrink-0 place-items-center rounded-full hover:bg-white/10';

/** The now-playing bar, shown on every page while something plays; it acts on the active player (local or remote). */
export default function AudioBar() {
    const np = createMemo(() => nowPlaying());
    const [panel, setPanel] = createSignal<Panel>(null);
    connectRemote();
    const toggle = (name: Panel) => setPanel(panel() === name ? null : name);

    return (
        <Show when={np().item}>
            {(song) => (
                <section class="fixed inset-x-0 bottom-0 z-40 bg-panel/95 text-sm shadow-xl" aria-label="Lecture en cours">
                    <Show when={panel() === 'queue'}>
                        <QueueList />
                    </Show>
                    <Show when={panel() === 'lyrics'}>
                        <LyricsView compact itemId={song().Id} />
                    </Show>
                    <input
                        type="range"
                        aria-label="Position"
                        class="block h-2 w-full"
                        min="0"
                        max={np().runtimeTicks / 1e7 || 1}
                        step="1"
                        value={np().positionTicks / 1e7}
                        onInput={(e) => player.seek(Number(e.currentTarget.value) * 1e7)}
                    />
                    <div class="flex items-center px-3 py-1">
                        <Show when={imageUrl(song(), 'Primary', 96)}>{(src) => <img src={src()} alt="" class="mr-3 h-12 w-12 rounded object-cover" />}</Show>
                        <div class="min-w-0 flex-1">
                            <p class="truncate">{song().Name}</p>
                            <p class="truncate text-xs text-muted">
                                {(song().Artists as string[] | undefined)?.join(', ')} · {clock(np().positionTicks / 1e7)} / {clock(np().runtimeTicks / 1e7)}
                            </p>
                        </div>
                        <button type="button" data-nav class={button} aria-label="Aléatoire" onClick={player.toggleShuffle}>
                            <Icon name="shuffle" class={np().shuffled ? 'text-accent' : ''} />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Précédent" onClick={player.previous}>
                            <Icon name="skip_previous" />
                        </button>
                        <button type="button" data-nav class={button} aria-label={np().paused ? 'Lire' : 'Pause'} onClick={player.togglePause}>
                            <Icon name={np().paused ? 'play_arrow' : 'pause'} />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Suivant" onClick={player.next}>
                            <Icon name="skip_next" />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Répéter" onClick={player.cycleRepeat}>
                            <Icon name={np().repeat === 'one' ? 'repeat_one' : 'repeat'} class={np().repeat === 'none' ? '' : 'text-accent'} />
                        </button>
                        <Show when={song().HasLyrics}>
                            <button type="button" data-nav class={button} aria-label="Paroles" onClick={() => toggle('lyrics')}>
                                <Icon name="lyrics" />
                            </button>
                        </Show>
                        <Link href="/web/lyrics" class={button} aria-label="Page des paroles" data-nav>
                            <Icon name="open_in_new" />
                        </Link>
                        <button type="button" data-nav class={button} aria-label="File d'attente" onClick={() => toggle('queue')}>
                            <Icon name="queue_music" />
                        </button>
                        <Link href="/web/queue" class={button} aria-label="Lecture en cours" data-nav>
                            <Icon name="playlist_play" />
                        </Link>
                        <button type="button" data-nav class={button} aria-label="Plus" onClick={() => void openItemMenu(song(), { inList: true, siblings: np().queue })}>
                            <Icon name="more_vert" />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Arrêter" onClick={player.stop}>
                            <Icon name="stop" />
                        </button>
                    </div>
                </section>
            )}
        </Show>
    );
}
