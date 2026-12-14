import { Link } from '../../lib/inertia';
import { For, Show, createEffect, createSignal, on, onCleanup } from 'solid-js';
import type { JSX } from 'solid-js';
import type { CardShape } from '../../types';
import type { Entry } from '../../lib/items';
import Card from './Card';
import Icon from '../atoms/Icon';
import { t } from '../../lib/i18n';
import { isTv } from '../../hooks/appearance';
import { isHeld, movedAt, popWidth } from '../../input/nav';
import { createVisibilityObserver } from '@solid-primitives/intersection-observer';

// Read at each use: at module load the user, so a TV layout chosen in the preferences, is not known yet.
// On TV every built card is rastered with its picture, even off to the right: build a screen and one more, not a batch.
const batch = () => (isTv() ? 7 : 10);
// A TV builds a row's screenful at once, one row per frame: a row appears whole, not card by card.
const perFrame = () => (isTv() ? batch() : 2);
// While the remote repeats (a move every 150 ms), no card is built: each frame building some misses its vsync on TV.
const quiet = () => (isTv() ? 220 : 50);
// The budget is the page's, not each row's: rows arriving together share it.
let frameAt = 0;
let used = 0;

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
    const [want, setWant] = createSignal(batch());
    // Empty at first: rows answered by one fetch would mount their first cards all in that one task.
    const [shown, setShown] = createSignal(0);
    let grow = 0;
    // Entering or leaving the row opens or folds the gap with a transition (card.css, [data-pop]); moving along it never does.
    let popTimer = 0;
    // The cards after `card` slide from where they stood: by `-room` when it opens, by `room` when it folds. Composited, once per row entered or left.
    const slide = (card: Element | null, open: boolean) => {
        if (!(card instanceof HTMLElement) || card.parentElement !== box || card.dataset.pops === undefined) return;
        const room = (open ? -1 : 1) * (popWidth(card) - card.offsetWidth);
        const end = box.scrollLeft + box.clientWidth;
        for (let next = card.nextElementSibling as HTMLElement | null; next && next.offsetLeft < end + Math.abs(room); next = next.nextElementSibling as HTMLElement | null)
            next.animate?.([{ transform: `translateX(${room}px)` }, { transform: 'none' }], { duration: 200, easing: 'ease-out' });
    };
    // A step along the row moves the room for the panel from one card to the next: the cards between them slide there instead of jumping,
    // and the panel slides from where the last one stood, over the cards. The focus has already left when focusout fires, so the room is
    // reckoned, not measured: the cards up to the new one lose the old card's room, or gain the new card's.
    let from: HTMLElement | null = null;
    let popLeft: number | undefined;
    const cardOf = (n: unknown) => (n instanceof Element ? n.closest<HTMLElement>('.scroller > [data-pops]') : null);
    // Measured as the key goes down, while its card still holds the focus: read in focusout, the layout has no room for any panel and the row clamps its scroll back.
    let pending: number | undefined;
    const measure = () => (pending = cardOf(document.activeElement)?.querySelector('.card-pop')?.getBoundingClientRect().left);
    const keep = (e: Event) => {
        from = cardOf(e.target);
        popLeft = pending;
        pending = undefined;
    };
    const glide = (el: Element, dx: number) => Math.abs(dx) > 1 && el.animate?.([{ transform: `translateX(${dx}px)` }, { transform: 'none' }], { duration: 140, easing: 'ease-out' });
    const shift = (e: Event) => {
        const was = from;
        from = null;
        const to = cardOf(e.target);
        if (!was || !to || was === to || was.parentElement !== box) return;
        const kids = [...box.children];
        const [i, j] = [kids.indexOf(was), kids.indexOf(to)];
        const dx = j > i ? popWidth(was) - was.offsetWidth : to.offsetWidth - popWidth(to);
        // The panel measured before its card starts sliding: an animation shows in getBoundingClientRect at once.
        const pop = to.querySelector('.card-pop');
        if (pop && popLeft !== undefined) glide(pop, popLeft - pop.getBoundingClientRect().left - (j > i ? dx : 0));
        for (const c of j > i ? kids.slice(i + 1, j + 1) : kids.slice(j + 1, i + 1)) glide(c, dx);
    };
    const animate = (on: boolean) => {
        clearTimeout(popTimer);
        box.toggleAttribute('data-pop', on);
        if (on) popTimer = window.setTimeout(() => box.removeAttribute('data-pop'), 260);
    };
    const across = (to: EventTarget | null) => isTv() && !(to && box.contains(to as Node));
    // A held key may land on a skeleton: when the real cards take its place, the focus goes on to the first one.
    let handOn = false;
    // A held arrow nearing the last built card: the row builds on while the remote repeats, else the cursor stops there.
    let pressing = false;
    // On TV a row builds its cards only near the screen: after a held key, the rows flown past would otherwise all fill at once.
    // Its first card comes from further away, even while the remote moves: the page glides behind a held key, and an empty row
    // has nothing to land on, so the move would skip it.
    // A signal, not `box`: the section remounts when the row empties and fills again, and the observers must follow its new scroller.
    const [scroller, setScroller] = createSignal<HTMLDivElement>();
    const near = isTv() ? createVisibilityObserver({ rootMargin: '100% 0px' })(scroller) : () => true;
    const ahead = isTv() ? createVisibilityObserver({ rootMargin: '200% 0px' })(scroller) : () => true;
    const fill = (now: number) => {
        grow = 0;
        const first = shown() === 0 && ahead();
        if (!(near() || first) || shown() >= Math.min(want(), props.items.length)) return;
        if (now !== frameAt) [frameAt, used] = [now, 0];
        if (used < perFrame() && (first || pressing || performance.now() - movedAt() > quiet())) {
            used += perFrame();
            pressing = false;
            setShown((n) => n + perFrame());
            if (handOn && !props.card && document.activeElement === document.body) {
                handOn = false;
                box.querySelector<HTMLElement>('a[href], [data-nav]')?.focus({ preventScroll: true });
            }
        }
        grow = requestAnimationFrame(fill);
    };
    createEffect(() => (want(), props.items.length, near(), ahead(), grow || (grow = requestAnimationFrame(fill))));
    // A skeleton row turning real starts over: its first cards would otherwise all replace the skeletons in one frame.
    createEffect(on(() => props.card, () => (setShown(0), grow || (grow = requestAnimationFrame(fill))), { defer: true }));

    const update = () => {
        frame = 0;
        setAtStart(box.scrollLeft <= 0);
        const left = box.scrollWidth - box.scrollLeft - box.clientWidth;
        if (left < box.clientWidth / 3 && shown() >= want() && want() < props.items.length) setWant((n) => n + batch());
        setAtEnd(left <= 1 && shown() >= props.items.length);
    };
    const step = (dir: number) => box.scrollBy({ left: dir * box.clientWidth, behavior: 'smooth' });
    onCleanup(() => (cancelAnimationFrame(frame), cancelAnimationFrame(grow), clearTimeout(popTimer)));

    return (
        <Show when={props.items.length > 0}>
            {/* No content-visibility: a skipped row styles all its cards at once, the moment it scrolls into view. */}
            <section ref={props.ref} class="mt-2 mb-4">
                <div class="flex items-center justify-between pt-3 pb-1">
                    <h2 class="text-2xl font-semibold">
                        <Show when={!isTv() && props.href} fallback={props.title}>
                            {(href) => (
                                <Link href={href()} class="focusable inline-flex items-center space-x-2 rounded" data-nav>
                                    <span>{props.title}</span>
                                    <Icon name="arrow_circle_right" size={22} class="text-muted" />
                                </Link>
                            )}
                        </Show>
                    </h2>
                    {/* The arrows scroll a row by moving through it: the chevrons are the mouse's, hidden on TV and out of the arrows' way elsewhere. */}
                    <Show when={!isTv()}>
                        <div class="hidden space-x-2 md:flex">
                            <button type="button" class="icon icon-button" tabindex={-1} aria-label={t('common.previous')} disabled={atStart()} onClick={() => step(-1)}>
                                <Icon name="chevron_left" />
                            </button>
                            <button type="button" class="icon icon-button" tabindex={-1} aria-label={t('common.next')} disabled={atEnd()} onClick={() => step(1)}>
                                <Icon name="chevron_right" />
                            </button>
                        </div>
                    </Show>
                </div>
                <div
                    ref={(el) => {
                        box = el;
                        setScroller(el);
                        el.addEventListener('keydown', () => isTv() && measure(), true);
                        el.addEventListener('focusout', (e) => isTv() && !across(e.relatedTarget) && keep(e), true);
                        // Pointer screens: the hovered card opens the same panel, and the row moves as under the remote.
                        el.addEventListener(
                            'mouseout',
                            (e) => {
                                const was = cardOf(e.target);
                                const to = cardOf(e.relatedTarget);
                                if (isTv() || !was || was === to) return;
                                if (to) {
                                    pending = was.querySelector('.card-pop')?.getBoundingClientRect().left;
                                    keep(e);
                                } else {
                                    animate(true);
                                    slide(was, false);
                                }
                            },
                            true,
                        );
                        // Measured once its cards are laid out, not as it is created empty.
                        frame = requestAnimationFrame(update);
                    }}
                    onFocusIn={(e) => {
                        if (isTv() && !across(e.relatedTarget)) shift(e);
                        if (isTv() && !isHeld()) animate(across(e.relatedTarget));
                        if (isTv() && !isHeld() && across(e.relatedTarget)) slide((e.target as Element).closest('.scroller > *'), true);
                        const card = (e.target as Element).closest('.scroller > *');
                        handOn = (e.target as Element).matches('.skeleton');
                        pressing = !!card && Array.prototype.indexOf.call(box.children, card) >= shown() - 3;
                        if (pressing && !grow) grow = requestAnimationFrame(fill);
                    }}
                    onMouseOver={(e) => {
                        const to = cardOf(e.target);
                        const was = cardOf(e.relatedTarget);
                        if (isTv() || !to || was === to) return;
                        if (was) shift(e);
                        else {
                            animate(true);
                            slide(to, true);
                        }
                    }}
                    onFocusOut={(e) => {
                        if (e.relatedTarget) handOn = false;
                        if (isTv() && !isHeld()) animate(across(e.relatedTarget));
                        if (isTv() && !isHeld() && across(e.relatedTarget)) slide((e.target as Element).closest('.scroller > *'), false);
                    }}
                    onScroll={() => {
                        if (!frame) frame = requestAnimationFrame(update);
                    }}
                    // While cards (or skeletons) are still joining, the row keeps a full row's height: growing, it would shift and re-raster the page below.
                    data-filling={shown() < Math.min(want(), props.items.length) || (props.card && props.shape) ? (props.shape ?? 'cards') : undefined}
                    // On TV glide.ts eases the scroll: snapping would pull every step back onto a card.
                    class={`scroller rail ${isTv() ? '' : 'snap-x snap-proximity [&>*]:snap-start'}`}
                >
                    <For each={props.items.slice(0, shown())}>
                        {(item) => (props.card ? props.card(item) : <Card item={item} shape={props.shape} />)}
                    </For>
                </div>
            </section>
        </Show>
    );
}
