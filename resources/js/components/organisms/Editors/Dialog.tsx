import { For, Show, createSignal } from 'solid-js';
import type { BaseItem } from '../../../types';

export type EditorProps = { item: BaseItem; onChange: () => void; onClose: () => void };

export function Input(props: {
    label: string;
    value: string | number | undefined | null;
    onInput: (v: string) => void;
    type?: string;
}) {
    return (
        <label class="block">
            <span class="label">{props.label}</span>
            <input
                class="field mt-1 w-full"
                data-nav
                type={props.type ?? 'text'}
                value={props.value ?? ''}
                onInput={(e) => props.onInput(e.currentTarget.value)}
            />
        </label>
    );
}

export function Choice(props: {
    label: string;
    value: string | undefined | null;
    options: { value: string; name: string }[];
    onInput: (v: string) => void;
}) {
    return (
        <label class="block">
            <span class="label">{props.label}</span>
            <select class="field mt-1 w-full" data-nav onChange={(e) => props.onInput(e.currentTarget.value)}>
                <For each={props.options}>
                    {(o) => (
                        <option value={o.value} selected={o.value === (props.value ?? '')}>
                            {o.name}
                        </option>
                    )}
                </For>
            </select>
        </label>
    );
}

/** An editable list of strings, one chip each, with an input to add more. */
export function Tags(props: { label: string; value: string[]; onChange: (v: string[]) => void }) {
    const [text, setText] = createSignal('');
    const add = () => {
        const t = text().trim();
        if (t && !props.value.includes(t)) props.onChange([...props.value, t]);
        setText('');
    };
    return (
        <div>
            <span class="label">{props.label}</span>
            <div class="mt-1 flex flex-wrap">
                <For each={props.value}>
                    {(t) => (
                        <button
                            type="button"
                            class="chip focusable mr-2 mb-2"
                            data-nav
                            title="Retirer"
                            onClick={() => props.onChange(props.value.filter((x) => x !== t))}
                        >
                            {t} ✕
                        </button>
                    )}
                </For>
            </div>
            <div class="mt-1 flex space-x-2">
                <input
                    class="field min-w-0 flex-1"
                    aria-label={props.label}
                    data-nav
                    value={text()}
                    onInput={(e) => setText(e.currentTarget.value)}
                    onKeyDown={(e) => e.key === 'Enter' && (e.preventDefault(), add())}
                />
                <button type="button" class="btn" data-nav onClick={add}>
                    Ajouter
                </button>
            </div>
        </div>
    );
}

export function Notice(props: { error?: string | null; empty?: string | false }) {
    return (
        <>
            <Show when={props.error}>
                <p class="text-red-300">{props.error}</p>
            </Show>
            <Show when={props.empty}>
                <p class="text-soft">{props.empty}</p>
            </Show>
        </>
    );
}
