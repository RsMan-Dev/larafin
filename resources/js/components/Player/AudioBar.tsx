import { For, Show, createResource, createSignal, onCleanup } from 'solid-js';
import { api, imageUrl } from '../../api';
import Icon from '../Icon';
import { openItemMenu } from '../ItemMenu';
import { clock } from './Osd';
import { player } from './controller';
import { connectRemote } from './remote';

type Lyrics = { Lyrics: { Text: string; Start?: number }[] };
type Panel = 'queue' | 'lyrics' | null;

const button = 'focusable grid h-10 w-10 shrink-0 place-items-center rounded-full hover:bg-white/10';

function QueuePanel() {
    return (
        <ol class="max-h-80 overflow-y-auto p-2" aria-label="File d'attente">
            <For each={player.queue()}>
                {(song, i) => (
                    <li class={`flex items-center rounded ${i() === player.index() ? 'bg-white/10' : ''}`}>
                        <button type="button" data-nav class="focusable h-12 min-w-0 flex-1 truncate px-3 text-left" onClick={() => player.jump(i())}>
                            {song.Name}
                            <span class="ml-2 text-xs text-muted">{(song.Artists as string[] | undefined)?.join(', ')}</span>
                        </button>
                        <button type="button" data-nav class={button} aria-label="Monter" disabled={i() === 0} onClick={() => player.move(i(), i() - 1)}>
                            <Icon name="arrow_upward" size={20} />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Plus" onClick={() => void openItemMenu(song, { inList: true, siblings: player.queue() })}>
                            <Icon name="more_vert" size={20} />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Retirer" onClick={() => player.remove(i())}>
                            <Icon name="close" size={20} />
                        </button>
                    </li>
                )}
            </For>
        </ol>
    );
}

function LyricsPanel(props: { id: string; seconds: number }) {
    const [lyrics] = createResource(
        () => props.id,
        (id) => api<Lyrics>(`/Audio/${id}/lyrics`).catch(() => ({ Lyrics: [] }) as Lyrics),
    );
    // Start is in ticks; a line is sung from its Start until the next one's.
    const active = () => {
        const lines = lyrics()?.Lyrics ?? [];
        let at = -1;
        lines.forEach((l, i) => l.Start != null && l.Start / 1e7 <= props.seconds && (at = i));
        return at;
    };
    return (
        <div class="max-h-80 space-y-1 overflow-y-auto p-4 text-center">
            <Show when={lyrics()?.Lyrics.length} fallback={<p class="text-muted">Aucune parole.</p>}>
                <For each={lyrics()?.Lyrics}>
                    {(line, i) => (
                        <p class={i() === active() ? 'text-lg font-medium text-white' : 'text-soft'} ref={(el) => i() === active() && queueMicrotask(() => el.scrollIntoView({ block: 'center' }))}>
                            {line.Text || ' '}
                        </p>
                    )}
                </For>
            </Show>
        </div>
    );
}

/** The now-playing bar of the audio queue, shown on every page while a queue exists. */
export default function AudioBar() {
    const [seconds, setSeconds] = createSignal(player.state.positionTicks / 1e7);
    const [paused, setPaused] = createSignal(player.state.paused);
    const [panel, setPanel] = createSignal<Panel>(null);
    onCleanup(
        player.subscribe((s) => {
            setSeconds(s.positionTicks / 1e7);
            setPaused(s.paused);
        }),
    );
    connectRemote();
    const toggle = (name: Panel) => setPanel(panel() === name ? null : name);

    return (
        <Show when={player.current()}>
            {(song) => (
                <section class="fixed inset-x-0 bottom-0 z-40 bg-panel/95 text-sm shadow-xl" aria-label="Lecture en cours">
                    <Show when={panel() === 'queue'}>
                        <QueuePanel />
                    </Show>
                    <Show when={panel() === 'lyrics'}>
                        <LyricsPanel id={song().Id} seconds={seconds()} />
                    </Show>
                    <input
                        type="range"
                        aria-label="Position"
                        class="block h-2 w-full"
                        min="0"
                        max={player.duration() || 1}
                        step="1"
                        value={seconds()}
                        onInput={(e) => player.seek(Number(e.currentTarget.value) * 1e7)}
                    />
                    <div class="flex items-center px-3 py-1">
                        <Show when={imageUrl(song(), 'Primary', 96)}>{(src) => <img src={src()} alt="" class="mr-3 h-12 w-12 rounded object-cover" />}</Show>
                        <div class="min-w-0 flex-1">
                            <p class="truncate">{song().Name}</p>
                            <p class="truncate text-xs text-muted">
                                {(song().Artists as string[] | undefined)?.join(', ')} · {clock(seconds())} / {clock(player.duration())}
                            </p>
                        </div>
                        <button type="button" data-nav class={button} aria-label="Aléatoire" onClick={player.toggleShuffle}>
                            <Icon name="shuffle" class={player.shuffled() ? 'text-accent' : ''} />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Précédent" onClick={player.previous}>
                            <Icon name="skip_previous" />
                        </button>
                        <button type="button" data-nav class={button} aria-label={paused() ? 'Lire' : 'Pause'} onClick={player.togglePause}>
                            <Icon name={paused() ? 'play_arrow' : 'pause'} />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Suivant" onClick={player.next}>
                            <Icon name="skip_next" />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Répéter" onClick={player.cycleRepeat}>
                            <Icon name={player.repeat() === 'one' ? 'repeat_one' : 'repeat'} class={player.repeat() === 'none' ? '' : 'text-accent'} />
                        </button>
                        <Show when={song().HasLyrics}>
                            <button type="button" data-nav class={button} aria-label="Paroles" onClick={() => toggle('lyrics')}>
                                <Icon name="lyrics" />
                            </button>
                        </Show>
                        <button type="button" data-nav class={button} aria-label="File d'attente" onClick={() => toggle('queue')}>
                            <Icon name="queue_music" />
                        </button>
                        <button type="button" data-nav class={button} aria-label="Plus" onClick={() => void openItemMenu(song(), { inList: true, siblings: player.queue() })}>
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
