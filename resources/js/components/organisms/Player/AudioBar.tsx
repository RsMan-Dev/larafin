import { Link } from '../../../lib/inertia';
import { Show, createMemo, createSignal } from 'solid-js';
import { imageUrl } from '../../../lib/items';
import Icon from '../../atoms/Icon';
import { openItemMenu } from '../ItemMenu/open';
import { clock } from '../../../lib/time';
import LyricsView from './LyricsView';
import QueueList from './QueueList';
import { player } from '../../../player/controller';
import { nowPlaying } from '../../../player/nowplaying';
import { connectRemote } from '../../../player/remote';

type Panel = 'queue' | 'lyrics' | null;


/** The now-playing bar, shown on every page while something plays; it acts on the active player (local or remote). */
export default function AudioBar() {
    const np = createMemo(() => nowPlaying());
    const [panel, setPanel] = createSignal<Panel>(null);
    connectRemote();
    const toggle = (name: Panel) => setPanel(panel() === name ? null : name);

    return (
        <Show when={np().item}>
            {(song) => (
                <>
                <div class="h-24" />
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
                        <button type="button" data-nav class="icon" aria-label="Aléatoire" onClick={player.toggleShuffle}>
                            <Icon name="shuffle" class={np().shuffled ? 'text-accent' : ''} />
                        </button>
                        <button type="button" data-nav class="icon" aria-label="Précédent" onClick={player.previous}>
                            <Icon name="skip_previous" />
                        </button>
                        <button type="button" data-nav class="icon" aria-label={np().paused ? 'Lire' : 'Pause'} onClick={player.togglePause}>
                            <Icon name={np().paused ? 'play_arrow' : 'pause'} />
                        </button>
                        <button type="button" data-nav class="icon" aria-label="Suivant" onClick={player.next}>
                            <Icon name="skip_next" />
                        </button>
                        <button type="button" data-nav class="icon" aria-label="Répéter" onClick={player.cycleRepeat}>
                            <Icon name={np().repeat === 'one' ? 'repeat_one' : 'repeat'} class={np().repeat === 'none' ? '' : 'text-accent'} />
                        </button>
                        <Show when={song().HasLyrics}>
                            <button type="button" data-nav class="icon" aria-label="Paroles" onClick={() => toggle('lyrics')}>
                                <Icon name="lyrics" />
                            </button>
                        </Show>
                        <Link href="/web/lyrics" class="btn icon" aria-label="Page des paroles" data-nav>
                            <Icon name="open_in_new" />
                        </Link>
                        <button type="button" data-nav class="icon" aria-label="File d'attente" onClick={() => toggle('queue')}>
                            <Icon name="queue_music" />
                        </button>
                        <Link href="/web/queue" class="btn icon" aria-label="Lecture en cours" data-nav>
                            <Icon name="playlist_play" />
                        </Link>
                        <button type="button" data-nav class="icon" aria-label="Plus" onClick={() => void openItemMenu(song(), { inList: true, siblings: np().queue })}>
                            <Icon name="more_vert" />
                        </button>
                        <button type="button" data-nav class="icon" aria-label="Arrêter" onClick={player.stop}>
                            <Icon name="stop" />
                        </button>
                    </div>
                </section>
                </>
            )}
        </Show>
    );
}
