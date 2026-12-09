const shown = new WeakMap<object, ReturnType<typeof setTimeout>>();

/** Shows a text for 2.5 s through the given setter; a newer text restarts the delay rather than being cut short. */
export function flash(set: (text: string | null) => void, text: string) {
    clearTimeout(shown.get(set));
    set(text);
    shown.set(set, setTimeout(() => set(null), 2500));
}

import { Show } from 'solid-js';

export default function Toast(props: { text: string | null }) {
    return (
        <Show when={props.text}>
            <p role="status" class="toast">
                {props.text}
            </p>
        </Show>
    );
}
