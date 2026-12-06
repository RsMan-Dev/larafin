import { makeEventListener } from '@solid-primitives/event-listener';
import { Link } from 'inertia-adapter-solid';
import { Show, createSignal, onMount } from 'solid-js';
import { toggleFavorite, togglePlayed } from '../../api';
import type { BaseItem, UserData } from '../../types';

export const playable = (item: BaseItem) =>
    ['Video', 'Audio', 'Photo', 'Book'].includes(item.MediaType ?? '') || ['Series', 'Season', 'BoxSet', 'PhotoAlbum'].includes(item.Type);


/** The "more" popover of a card; closes on an outside click or Escape. */
export default function CardMenu(props: {
    item: BaseItem;
    userData?: UserData;
    onChange: (data: UserData) => void;
    onClose: () => void;
}) {
    let root!: HTMLDivElement;
    const [flip, setFlip] = createSignal(false);
    const outside = (e: PointerEvent) => {
        if (!root.parentElement?.contains(e.target as Node)) props.onClose();
    };
    const escape = (e: KeyboardEvent) => {
        if (e.key === 'Escape') props.onClose();
    };
    onMount(() => {
        makeEventListener(document, 'pointerdown', outside);
        makeEventListener(document, 'keydown', escape);
        // Unscaled left edge: the pop-in animation scales the box around its centre.
        const r = root.getBoundingClientRect();
        setFlip(r.left + (r.width - root.offsetWidth) / 2 < 0);
    });

    return (
        <div
            ref={root}
            role="menu"
            class={`popover anim-pop pointer-events-auto absolute ${flip() ? 'left-2' : 'right-2'} bottom-12 z-20 w-56 overflow-hidden`}
        >
            <Show when={playable(props.item)}>
                <Link href={`/web/items/${props.item.Id}/play`} data-ticks={props.item.UserData?.PlaybackPositionTicks} data-media={props.item.MediaType} class="menu-item" role="menuitem" data-nav>
                    Lire
                </Link>
            </Show>
            <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => void togglePlayed(props.item).then(props.onChange)}>
                {props.userData?.Played ? 'Marquer comme non vu' : 'Marquer comme vu'}
            </button>
            <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => void toggleFavorite(props.item).then(props.onChange)}>
                {props.userData?.IsFavorite ? 'Retirer des favoris' : 'Ajouter aux favoris'}
            </button>
            <Show when={props.item.SeriesId}>
                {(id) => (
                    <Link href={`/web/items/${id()}`} class="menu-item" role="menuitem" data-nav>
                        Voir la série
                    </Link>
                )}
            </Show>
        </div>
    );
}
