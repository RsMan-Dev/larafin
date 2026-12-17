import { Show, createUniqueId } from 'solid-js';

/** A labelled input with an optional hint. */
export default function TextField(props: {
    label: string;
    value: string | number | null | undefined;
    type?: string;
    min?: number;
    max?: number;
    required?: boolean;
    placeholder?: string;
    help?: string;
    onInput: (value: string) => void;
}) {
    const helpId = createUniqueId();
    return (
        <label class="form-field">
            {props.label}
            <input
                type={props.type ?? 'text'}
                min={props.min}
                max={props.max}
                required={props.required}
                placeholder={props.placeholder}
                value={props.value ?? ''}
                aria-describedby={props.help ? helpId : undefined}
                data-nav
                onInput={(e) => props.onInput(e.currentTarget.value)}
            />
            <Show when={props.help}>
                <small id={helpId}>{props.help}</small>
            </Show>
        </label>
    );
}
