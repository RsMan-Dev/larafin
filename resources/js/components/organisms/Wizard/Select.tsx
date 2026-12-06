import { For } from 'solid-js';

/** A labelled drop-down over [value, text] pairs. */
export default function Select(props: { label: string; value: string; options: [string, string][]; onChange: (v: string) => void }) {
    return (
        <label class="grid gap-1 text-sm text-muted">
            {props.label}
            <select class="field" onChange={(e) => props.onChange(e.currentTarget.value)}>
                <option value="" selected={!props.value} />
                <For each={props.options}>{([v, text]) => <option value={v} selected={v === props.value}>{text}</option>}</For>
            </select>
        </label>
    );
}
