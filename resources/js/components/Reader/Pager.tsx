import { For, Show, createEffect, createSignal, on, onCleanup, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import type { JSX } from 'solid-js';
import Icon from '../Icon';

type Zoom = { page: number; ox: number; oy: number; x: number; y: number };
const NO_ZOOM: Zoom = { page: -1, ox: 50, oy: 50, x: 0, y: 0 };

/** Sliding pages for the slideshow and the comics reader; only pages index-1..index+perView are mounted. */
export default function Pager<T>(props: {
    items: T[];
    index: number;
    onIndex: (i: number) => void;
    render: (item: T, i: number) => JSX.Element;
    perView?: 1 | 2;
    rtl?: boolean;
    zoom?: boolean;
    controls?: boolean;
    onTap?: () => void;
}) {
    const per = () => props.perView ?? 1;
    const last = () => Math.max(0, props.items.length - per());
    const [zoom, setZoom] = createSignal<Zoom>(NO_ZOOM);
    let swipe = { x: 0, y: 0 };
    let press = { x: 0, y: 0, sx: 0, sy: 0, moved: false };
    // a first click waits 300 ms: a second click inside that delay is a double tap, not a tap
    let tap = { time: 0, timer: 0 };

    const go = (i: number) => {
        const next = Math.min(last(), Math.max(0, i));
        if (next !== props.index) props.onIndex(next);
    };
    // rtl mirrors every direction: arrows, swipe, paging keys and the buttons
    const step = (dir: number) => go(props.index + (props.rtl ? -dir : dir) * per());

    const onKey = (e: KeyboardEvent) => {
        const keys: Record<string, () => void> = {
            ArrowRight: () => step(1),
            ArrowLeft: () => step(-1),
            PageDown: () => step(1),
            PageUp: () => step(-1),
            Home: () => go(0),
            End: () => go(last()),
        };
        if (!keys[e.key]) return;
        e.preventDefault();
        keys[e.key]();
    };
    onMount(() => makeEventListener(document, 'keydown', onKey));
    onCleanup(() => {
        clearTimeout(tap.timer);
    });
    createEffect(on(() => props.index, () => setZoom(NO_ZOOM), { defer: true }));

    const onTouchStart = (e: TouchEvent) => {
        swipe = { x: e.touches[0].clientX, y: e.touches[0].clientY };
    };
    const onTouchEnd = (e: TouchEvent) => {
        if (zoom().page >= 0) return;
        const dx = e.changedTouches[0].clientX - swipe.x;
        const dy = e.changedTouches[0].clientY - swipe.y;
        if (Math.abs(dx) >= 50 && Math.abs(dx) > Math.abs(dy)) step(dx < 0 ? 1 : -1);
    };

    const toggleZoom = (page: number, e: MouseEvent) => {
        if (zoom().page === page) return setZoom(NO_ZOOM);
        const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
        setZoom({ page, ox: ((e.clientX - r.left) / r.width) * 100, oy: ((e.clientY - r.top) / r.height) * 100, x: 0, y: 0 });
    };
    const onClick = (page: number, e: MouseEvent) => {
        if (press.moved) return;
        if (props.zoom === false) return props.onTap?.();
        clearTimeout(tap.timer);
        if (Date.now() - tap.time < 300) {
            tap.time = 0;
            return toggleZoom(page, e);
        }
        tap.time = Date.now();
        tap.timer = window.setTimeout(() => props.onTap?.(), 300);
    };

    const onDown = (e: PointerEvent) => {
        press = { x: e.clientX, y: e.clientY, sx: e.clientX, sy: e.clientY, moved: false };
    };
    const onMove = (e: PointerEvent) => {
        if (!e.buttons) return;
        if (Math.abs(e.clientX - press.sx) + Math.abs(e.clientY - press.sy) > 6) press.moved = true;
        const z = zoom();
        if (z.page >= 0) setZoom({ ...z, x: z.x + e.clientX - press.x, y: z.y + e.clientY - press.y });
        press.x = e.clientX;
        press.y = e.clientY;
    };

    const mounted = () => {
        const from = Math.max(0, props.index - 1);
        const to = Math.min(props.items.length - 1, props.index + per());
        return Array.from({ length: Math.max(0, to - from + 1) }, (_, k) => from + k);
    };
    const pageStyle = (i: number) => {
        const z = zoom();
        const on = z.page === i;
        const edge = props.rtl ? { right: `${(i * 100) / per()}%` } : { left: `${(i * 100) / per()}%` };
        return {
            width: `${100 / per()}%`,
            ...edge,
            transform: on ? `translate(${z.x}px, ${z.y}px) scale(2)` : undefined,
            'transform-origin': on ? `${z.ox}% ${z.oy}%` : undefined,
            'touch-action': on ? 'none' : undefined,
        };
    };

    const chevron = 'focusable pointer-events-auto grid h-[2.35rem] w-[2.35rem] place-items-center rounded-full bg-black/50 text-white disabled:opacity-40';

    return (
        <div class="relative h-full w-full overflow-hidden" onTouchStart={onTouchStart} onTouchEnd={onTouchEnd}>
            <div
                class="absolute inset-0"
                style={{
                    transform: `translateX(${((props.rtl ? 1 : -1) * props.index * 100) / per()}%)`,
                    transition: 'transform 240ms',
                }}
            >
                <For each={mounted()}>
                    {(i) => (
                        <div
                            class="absolute top-0 flex h-full items-center justify-center"
                            style={pageStyle(i)}
                            onPointerDown={onDown}
                            onPointerMove={onMove}
                            onClick={(e) => onClick(i, e)}
                        >
                            {props.render(props.items[i], i)}
                        </div>
                    )}
                </For>
            </div>
            <Show when={props.controls !== false}>
                <div class="pointer-events-none absolute inset-x-0 top-1/2 flex justify-between px-2">
                    <button type="button" class={chevron} data-nav aria-label={props.rtl ? 'Suivant' : 'Précédent'}
                        disabled={props.rtl ? props.index >= last() : props.index <= 0} onClick={() => step(-1)}>
                        <Icon name="chevron_left" />
                    </button>
                    <button type="button" class={chevron} data-nav aria-label={props.rtl ? 'Précédent' : 'Suivant'}
                        disabled={props.rtl ? props.index <= 0 : props.index >= last()} onClick={() => step(1)}>
                        <Icon name="chevron_right" />
                    </button>
                </div>
            </Show>
        </div>
    );
}
