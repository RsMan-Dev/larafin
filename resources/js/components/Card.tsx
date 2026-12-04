import { Link } from 'inertia-adapter-solid';
import { Show } from 'solid-js';
import type { Card as CardData } from '../types';

export const CARD_WIDTH = 200;
export const CARD_HEIGHT = 300;

/** A focusable poster: fixed size, no layout reads, focus drawn by outline only. */
export default function Card(props: { card: CardData }) {
    return (
        <Link
            href={`/web/items/${props.card.id}`}
            class="block shrink-0 rounded outline-hidden focus:outline-solid focus:outline-4 focus:outline-white"
            style={{ width: `${CARD_WIDTH}px`, contain: 'layout paint' }}
            data-nav
        >
            <div
                class="relative overflow-hidden rounded bg-neutral-800"
                style={{ width: `${CARD_WIDTH}px`, height: `${CARD_HEIGHT}px` }}
            >
                <Show when={props.card.image}>
                    <img
                        src={props.card.image!}
                        alt=""
                        width={CARD_WIDTH}
                        height={CARD_HEIGHT}
                        decoding="async"
                        loading="lazy"
                        class="h-full w-full object-cover"
                    />
                </Show>
                <Show when={props.card.played}>
                    <span class="absolute top-2 right-2 rounded-full bg-emerald-600 px-2 text-sm">✓</span>
                </Show>
                <Show when={props.card.progress}>
                    <div class="absolute right-0 bottom-0 left-0 h-1 bg-black/60">
                        <div class="h-full bg-sky-500" style={{ width: `${props.card.progress}%` }} />
                    </div>
                </Show>
            </div>
            <div class="mt-2 truncate text-sm text-white">{props.card.name}</div>
            <div class="truncate text-xs text-neutral-400">{props.card.subtitle ?? props.card.year ?? ''}</div>
        </Link>
    );
}
