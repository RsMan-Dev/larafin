import { Link } from 'inertia-adapter-solid';
import { Show, createSignal } from 'solid-js';
import type { Card as CardData } from '../types';

export const CARD_WIDTH = 200;
export const CARD_HEIGHT = 300;

/** A stable hue per item, so a missing poster still reads as its own tile. */
export const hue = (id: string) => {
    let h = 7;
    for (let i = 0; i < id.length; i++) h = (h * 31 + id.charCodeAt(i)) % 360;
    return h;
};

/** A focusable poster: fixed size, no layout reads, focus drawn by ring and transform only. */
export default function Card(props: { card: CardData; caption?: boolean }) {
    const [broken, setBroken] = createSignal(false);

    return (
        <Link
            href={`/web/items/${props.card.id}`}
            class="poster block shrink-0 rounded-xl"
            style={{ width: `${CARD_WIDTH}px`, contain: 'layout paint' }}
            data-nav
        >
            <div
                class="poster-frame relative overflow-hidden rounded-xl bg-raised"
                style={{ width: `${CARD_WIDTH}px`, height: `${CARD_HEIGHT}px` }}
            >
                <Show
                    when={props.card.image && !broken()}
                    fallback={
                        <div
                            class="flex h-full w-full flex-col justify-end p-4"
                            style={{
                                background: `linear-gradient(160deg, hsl(${hue(props.card.id)} 45% 28%), hsl(${(hue(props.card.id) + 40) % 360} 40% 12%))`,
                            }}
                        >
                            <span class="line-clamp-4 text-lg leading-tight font-semibold text-white/90">
                                {props.card.name}
                            </span>
                        </div>
                    }
                >
                    <img
                        src={props.card.image!}
                        alt=""
                        width={CARD_WIDTH}
                        height={CARD_HEIGHT}
                        decoding="async"
                        loading="lazy"
                        onError={() => setBroken(true)}
                        class="h-full w-full object-cover"
                    />
                </Show>
                <Show when={props.card.played}>
                    <span class="absolute top-2 right-2 grid h-7 w-7 place-items-center rounded-full bg-accent text-sm font-bold text-ink shadow">
                        ✓
                    </span>
                </Show>
                <Show when={props.card.progress}>
                    <div class="absolute right-2 bottom-2 left-2 h-1 overflow-hidden rounded-full bg-black/60">
                        <div class="h-full rounded-full bg-accent" style={{ width: `${props.card.progress}%` }} />
                    </div>
                </Show>
            </div>
            <Show when={props.caption !== false}>
                <div class="mt-3 truncate text-sm font-medium text-white">{props.card.name}</div>
                <div class="truncate text-xs text-muted">{props.card.subtitle ?? props.card.year ?? ''}</div>
            </Show>
        </Link>
    );
}
