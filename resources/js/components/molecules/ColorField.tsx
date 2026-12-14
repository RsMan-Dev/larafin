import { Show } from 'solid-js';

/** A labelled colour picker: a round swatch that opens the native picker, and its hex value. */
export default function ColorField(props: {
    label: string;
    value: string | null | undefined;
    help?: string;
    onInput: (value: string) => void;
}) {
    return (
        <label class="stack text-sm text-soft">
            {props.label}
            <span class="flex items-center">
                <input type="color" class="swatch" value={props.value ?? ''} data-nav onInput={(e) => props.onInput(e.currentTarget.value)} />
                <code class="ml-3 font-mono text-xs text-muted">{props.value}</code>
            </span>
            <Show when={props.help}>
                <small>{props.help}</small>
            </Show>
        </label>
    );
}
