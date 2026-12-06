import { Show } from 'solid-js';

/** Shows a text for 2.5 s through the given setter. */
export function flash(set: (text: string | null) => void, text: string) {
    set(text);
    setTimeout(() => set(null), 2500);
}

export default function Toast(props: { text: string | null }) {
    return (
        <Show when={props.text}>
            <p role="status" class="toast">
                {props.text}
            </p>
        </Show>
    );
}
