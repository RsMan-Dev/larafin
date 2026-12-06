import { Show } from 'solid-js';

/** An error banner, shown only when there is a text. */
export default function Alert(props: { text?: string | null }) {
    return (
        <Show when={props.text}>
            <p role="alert" class="alert">
                {props.text}
            </p>
        </Show>
    );
}
