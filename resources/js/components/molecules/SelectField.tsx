import { For, Show } from 'solid-js';

/** A labelled list; options are [value, text] pairs. */
export default function SelectField(props: {
    label: string;
    value: string | null | undefined;
    options: [string, string][];
    help?: string;
    onChange: (value: string) => void;
}) {
    return (
        <label class="stack text-sm text-soft">
            {props.label}
            <select data-nav onChange={(e) => props.onChange(e.currentTarget.value)}>
                <For each={props.options}>{([value, text]) => <option value={value} selected={value === (props.value ?? '')}>{text}</option>}</For>
            </select>
            <Show when={props.help}>
                <small>{props.help}</small>
            </Show>
        </label>
    );
}
