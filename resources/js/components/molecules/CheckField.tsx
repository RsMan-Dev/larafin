import { Show } from 'solid-js';

/** A checkbox with its text and an optional hint. */
export default function CheckField(props: { label: string; checked: boolean; disabled?: boolean; help?: string; onChange: (value: boolean) => void }) {
    return (
        <label class="check">
            <input
                type="checkbox"
                data-nav
                checked={props.checked}
                disabled={props.disabled}
                onChange={(e) => props.onChange(e.currentTarget.checked)}
            />
            {props.label}
            <Show when={props.help}>
                <small>{props.help}</small>
            </Show>
        </label>
    );
}
