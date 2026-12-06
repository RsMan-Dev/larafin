import { For, Show, createMemo, onCleanup, onMount } from 'solid-js';
import type { BaseItem } from '../../types';
import Icon from '../Icon';
import { openItemMenu } from '../ItemMenu';
import { clock } from './Osd';
import { nowPlaying, queueOps } from './nowplaying';
import { reorderable } from './reorder';

const button = 'focusable grid h-10 w-10 shrink-0 place-items-center rounded-full hover:bg-white/10';

const subtitle = (song: BaseItem) => ((song.Artists as string[] | undefined)?.join(', ') || song.SeriesName) ?? '';

/** The play queue, local or remote; every action goes through queueOps, so no state is copied here. */
export default function QueueList(props: { onChange?: () => void }) {
    const np = createMemo(() => nowPlaying());
    const act = (fn: () => void) => {
        fn();
        props.onChange?.();
    };
    let list!: HTMLOListElement;

    onMount(() => {
        const stop = reorderable(list, {
            handle: '[data-handle]',
            item: '[data-row]',
            onDrop: (from, to) => act(() => queueOps.move(from, to)),
        });
        onCleanup(stop);
    });

    return (
        <>
            <ol ref={list} class="max-h-80 overflow-y-auto p-2" aria-label="File d'attente">
                <For each={np().queue}>
                    {(song, i) => {
                        const cur = () => np().index === i();
                        return (
                            <li data-row data-nav class="flex items-center rounded" classList={{ current: cur(), 'bg-white/10': cur() }}>
                                <span data-handle class="grid h-12 w-8 shrink-0 cursor-grab place-items-center text-muted">
                                    <Icon name="drag_indicator" size={20} />
                                </span>
                                <button type="button" data-nav class="focusable flex h-12 min-w-0 flex-1 items-center px-2 text-left" onClick={() => act(() => queueOps.jump(i()))}>
                                    <Show when={cur()}>
                                        <Icon name={np().paused ? 'pause' : 'play_arrow'} class="mr-2 text-accent" size={18} />
                                    </Show>
                                    <span class="min-w-0 flex-1 truncate">
                                        {song.Name}
                                        <span class="ml-2 text-xs text-muted">{subtitle(song)}</span>
                                    </span>
                                    <span class="ml-2 shrink-0 text-xs text-muted">{clock((song.RunTimeTicks ?? 0) / 1e7)}</span>
                                </button>
                                <button
                                    type="button"
                                    data-nav
                                    class={button}
                                    aria-label="Plus"
                                    onClick={() => void openItemMenu(song, { inList: true, siblings: np().queue }).then(() => props.onChange?.())}
                                >
                                    <Icon name="more_vert" size={20} />
                                </button>
                                <button type="button" data-nav class={button} aria-label="Retirer" onClick={() => act(() => queueOps.remove(i()))}>
                                    <Icon name="close" size={20} />
                                </button>
                            </li>
                        );
                    }}
                </For>
            </ol>
            <Show when={np().queue.length === 0}>
                <p class="p-3 text-sm text-muted">La file d'attente est vide</p>
            </Show>
        </>
    );
}
