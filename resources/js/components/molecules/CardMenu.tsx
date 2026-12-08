import { makeEventListener } from '@solid-primitives/event-listener';
import { Link } from '../../lib/inertia';
import { Show, createSignal, onMount } from 'solid-js';
import { toggleFavorite, togglePlayed } from '../../lib/items';
import { playable } from './Card';
import { t } from '../../lib/i18n';
import type { Item, UserDataResource } from '../../api/types.gen';
import '../../platform/playLink';



/** The "more" popover of a card; closes on an outside click or Escape. */
export default function CardMenu(props: {
    item: Item;
    userData?: UserDataResource;
    onChange: (data: UserDataResource) => void;
    onClose: () => void;
}) {
    let root!: HTMLDivElement;
    const [flip, setFlip] = createSignal(false);
    onMount(() => {
        makeEventListener(document, 'pointerdown', (e) => {
            if (!root.parentElement?.contains(e.target as Node)) props.onClose();
        });
        makeEventListener(document, 'keydown', (e) => e.key === 'Escape' && props.onClose());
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
            {playable(props.item) && (
                <Link href={`/web/items/${props.item.Id}/play`} data-ticks={props.item.UserData?.PlaybackPositionTicks} data-media={props.item.MediaType} class="menu-item" role="menuitem" data-nav>
                    {t('common.play')}
                </Link>
            )}
            <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => void togglePlayed(props.item).then(props.onChange)}>
                {props.userData?.Played ? t('library.card.markUnplayed') : t('library.card.markPlayed')}
            </button>
            <button type="button" class="menu-item" role="menuitem" data-nav onClick={() => void toggleFavorite(props.item).then(props.onChange)}>
                {props.userData?.IsFavorite ? t('library.card.unfavorite') : t('library.card.addFavorite')}
            </button>
            <Show when={props.item.SeriesId}>
                {(id) => (
                    <Link href={`/web/items/${id()}`} class="menu-item" role="menuitem" data-nav>
                        {t('library.card.showSeries')}
                    </Link>
                )}
            </Show>
        </div>
    );
}
