import { Link } from 'inertia-adapter-solid';
import { Show, onCleanup, onMount } from 'solid-js';
import { toggleFavorite, togglePlayed } from '../api';
import type { BaseItem, UserData } from '../types';

export const playable = (item: BaseItem) =>
    item.MediaType === 'Video' || item.MediaType === 'Audio' || ['Series', 'Season', 'BoxSet'].includes(item.Type);

const ITEM = 'focusable flex w-full items-center whitespace-nowrap px-3 py-2 text-left text-sm text-soft hover:bg-white/10';

/** The "more" popover of a card; closes on an outside click or Escape. */
export default function CardMenu(props: {
    item: BaseItem;
    userData?: UserData;
    onChange: (data: UserData) => void;
    onClose: () => void;
}) {
    let root!: HTMLDivElement;
    const outside = (e: PointerEvent) => {
        if (!root.parentElement?.contains(e.target as Node)) props.onClose();
    };
    const escape = (e: KeyboardEvent) => {
        if (e.key === 'Escape') props.onClose();
    };
    onMount(() => {
        document.addEventListener('pointerdown', outside);
        document.addEventListener('keydown', escape);
    });
    onCleanup(() => {
        document.removeEventListener('pointerdown', outside);
        document.removeEventListener('keydown', escape);
    });

    return (
        <div
            ref={root}
            role="menu"
            class="pointer-events-auto absolute right-2 bottom-12 z-20 w-56 overflow-hidden rounded-lg bg-panel py-1 shadow-xl"
        >
            <Show when={playable(props.item)}>
                <Link href={`/web/items/${props.item.Id}/play`} data-ticks={props.item.UserData?.PlaybackPositionTicks} class={ITEM} data-nav>
                    Lire
                </Link>
            </Show>
            <button type="button" class={ITEM} data-nav onClick={() => void togglePlayed(props.item).then(props.onChange)}>
                {props.userData?.Played ? 'Marquer comme non vu' : 'Marquer comme vu'}
            </button>
            <button type="button" class={ITEM} data-nav onClick={() => void toggleFavorite(props.item).then(props.onChange)}>
                {props.userData?.IsFavorite ? 'Retirer des favoris' : 'Ajouter aux favoris'}
            </button>
            <Show when={props.item.SeriesId}>
                {(id) => (
                    <Link href={`/web/items/${id()}`} class={ITEM} data-nav>
                        Voir la série
                    </Link>
                )}
            </Show>
        </div>
    );
}
