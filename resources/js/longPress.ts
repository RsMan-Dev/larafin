import { makeEventListener } from '@solid-primitives/event-listener';
import { createTimer } from '@solid-primitives/timer';
import { createSignal, onMount } from 'solid-js';

/**
 * Calls `onLong` when a pointer stays on `el` for `ms` without moving 5 px; the click that ends the hold is swallowed.
 * `armed` picks the pointers that start a hold (default: main button).
 */
export function createLongPress(el: () => HTMLElement | undefined, onLong: () => void, ms = 550, armed: (e: PointerEvent) => boolean = (e) => e.button === 0) {
    const [press, setPress] = createSignal<[number, number]>();
    const stop = () => setPress(undefined);
    // Listeners on the element only: a window listener per card would run hundreds of times per pointer move.
    onMount(() => {
        const node = el()!;
        makeEventListener(node, 'pointerdown', (e: PointerEvent) => armed(e) && setPress([e.clientX, e.clientY]));
        for (const end of ['pointerup', 'pointercancel', 'pointerleave'] as const) makeEventListener(node, end, stop);
        makeEventListener(node, 'pointermove', (m: PointerEvent) => {
            const p = press();
            if (p && (Math.abs(m.clientX - p[0]) >= 5 || Math.abs(m.clientY - p[1]) >= 5)) stop();
        });
    });
    createTimer(
        () => {
            stop();
            onLong();
            // The release that ends the hold must not open the row nor untick it.
            const swallow = (c: Event) => (c.preventDefault(), c.stopPropagation());
            addEventListener('click', swallow, true);
            addEventListener('pointerup', () => setTimeout(() => removeEventListener('click', swallow, true)), { once: true });
        },
        () => (press() ? ms : false),
        setTimeout,
    );
}
