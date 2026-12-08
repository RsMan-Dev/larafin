import { Link } from '../../lib/inertia';
import { For, Show, createSignal, onCleanup } from 'solid-js';
import type { JSX } from 'solid-js';
import type { CardShape } from '../../types';
import type { Entry } from '../../lib/items';
import Card from './Card';
import Icon from '../atoms/Icon';
import { t } from '../../lib/i18n';
import { isTv } from '../../hooks/appearance';

const BATCH = 10;

/** A horizontal shelf; renders nothing when empty. Chevrons appear on desktop only. */
export default function Row(props: {
    title: string;
    href?: string;
    items: Entry[];
    shape?: CardShape;
    card?: (item: Entry) => JSX.Element;
    ref?: (el: HTMLElement) => void;
}) {
    let box!: HTMLDivElement;
    let frame = 0;
    const [atStart, setAtStart] = createSignal(true);
    const [atEnd, setAtEnd] = createSignal(true);
    // About a screen of cards is built at first, the rest a batch at a time as the row nears its end: a row arriving builds what shows.
    const [shown, setShown] = createSignal(BATCH);

    const update = () => {
        frame = 0;
        setAtStart(box.scrollLeft <= 0);
        const left = box.scrollWidth - box.scrollLeft - box.clientWidth;
        if (left < box.clientWidth / 3 && shown() < props.items.length) setShown((n) => n + BATCH);
        setAtEnd(left <= 1 && shown() >= props.items.length);
    };
    const step = (dir: number) => box.scrollBy({ left: dir * box.clientWidth, behavior: 'smooth' });
    onCleanup(() => cancelAnimationFrame(frame));

    return (
        <Show when={props.items.length > 0}>
            {/* Rows far from the screen skip style, layout and paint; nav.ts leaves their controls out unmeasured. */}
            <section ref={props.ref} class="mt-2 mb-4 [content-visibility:auto] [contain-intrinsic-size:auto_24rem]">
                <div class="flex items-center justify-between pt-[0.75rem] pb-[0.3rem]">
                    <h2 class="text-[1.5rem] font-semibold">
                        <Show when={!isTv() && props.href} fallback={props.title}>
                            {(href) => (
                                <Link href={href()} class="focusable inline-flex items-center space-x-2 rounded" data-nav>
                                    <span>{props.title}</span>
                                    <Icon name="arrow_circle_right" size={22} class="text-muted" />
                                </Link>
                            )}
                        </Show>
                    </h2>
                    {/* A remote scrolls the row by moving through it: the chevrons would only catch Right at a row's end. */}
                    <div class={`hidden space-x-2 ${isTv() ? '' : 'md:flex'}`}>
                        <button type="button" class="icon h-[2.35rem] w-[2.35rem] text-white disabled:opacity-40" data-nav aria-label={t('common.previous')} disabled={atStart()} onClick={() => step(-1)}>
                            <Icon name="chevron_left" />
                        </button>
                        <button type="button" class="icon h-[2.35rem] w-[2.35rem] text-white disabled:opacity-40" data-nav aria-label={t('common.next')} disabled={atEnd()} onClick={() => step(1)}>
                            <Icon name="chevron_right" />
                        </button>
                    </div>
                </div>
                <div
                    ref={(el) => {
                        box = el;
                        // Measured once its cards are laid out, not as it is created empty.
                        frame = requestAnimationFrame(update);
                    }}
                    onScroll={() => {
                        if (!frame) frame = requestAnimationFrame(update);
                    }}
                    // On TV glide.ts eases the scroll: snapping would pull every step back onto a card.
                    class={`scroller flex space-x-[0.75rem] overflow-x-auto py-[0.375rem] ${isTv() ? '' : 'snap-x snap-proximity [&>*]:snap-start'}`}
                >
                    <For each={props.items.slice(0, shown())}>
                        {(item) => (props.card ? props.card(item) : <Card item={item} shape={props.shape} />)}
                    </For>
                </div>
            </section>
        </Show>
    );
}
