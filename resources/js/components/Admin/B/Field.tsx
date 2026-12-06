import { For, createSignal } from 'solid-js';
import type { JSX } from 'solid-js';


export function Input(props: {
    label: string;
    value: string | number;
    type?: string;
    min?: number;
    max?: number;
    onInput: (value: string) => void;
}) {
    return (
        <label class="flex flex-col space-y-2 text-sm text-muted">
            {props.label}
            <input
                type={props.type ?? 'text'}
                min={props.min}
                max={props.max}
                value={props.value}
                data-nav
                class="field w-full"
                onInput={(e) => props.onInput(e.currentTarget.value)}
            />
        </label>
    );
}

export function Check(props: { label: string; checked: boolean; disabled?: boolean; onChange: (value: boolean) => void }) {
    return (
        <label class="flex items-center space-x-3 py-1">
            <input
                type="checkbox"
                data-nav
                class="focusable h-5 w-5 accent-accent"
                checked={props.checked}
                disabled={props.disabled}
                onChange={(e) => props.onChange(e.currentTarget.checked)}
            />
            {props.label}
        </label>
    );
}

export function Tags(props: { label: string; values: string[]; onChange: (values: string[]) => void }) {
    const [text, setText] = createSignal('');
    const add = (e: KeyboardEvent) => {
        const tag = text().trim();
        if (e.key !== 'Enter' || !tag) return;
        e.preventDefault();
        if (!props.values.includes(tag)) props.onChange([...props.values, tag]);
        setText('');
    };
    return (
        <label class="flex flex-col space-y-2 text-sm text-muted">
            {props.label}
            <input
                type="text"
                value={text()}
                data-nav
                class="field w-full"
                onInput={(e) => setText(e.currentTarget.value)}
                onKeyDown={add}
            />
            <span class="flex flex-wrap -ml-2 -mb-2 *:ml-2 *:mb-2">
                <For each={props.values}>
                    {(tag) => (
                        <button
                            type="button"
                            data-nav
                            aria-label={`Retirer ${tag}`}
                            class="focusable chip mb-2"
                            onClick={() => props.onChange(props.values.filter((v) => v !== tag))}
                        >
                            {tag} ×
                        </button>
                    )}
                </For>
            </span>
        </label>
    );
}

export function Save(props: { children?: JSX.Element; onClick: () => void }) {
    return (
        <button
            type="button"
            data-nav
            class="btn primary mt-4 self-start"
            onClick={props.onClick}
        >
            {props.children ?? 'Enregistrer'}
        </button>
    );
}
