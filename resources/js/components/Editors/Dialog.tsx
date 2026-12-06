import { For, Show, createSignal, onCleanup, onMount, type JSX } from 'solid-js';
import type { BaseItem } from '../../types';

export type EditorProps = { item: BaseItem; onChange: () => void; onClose: () => void };

/** Modal shell of every editor: Escape or a click on the backdrop closes it. */
export function Dialog(props: { title: string; onClose: () => void; children: JSX.Element; footer?: JSX.Element }) {
    onMount(() => {
        const key = (e: KeyboardEvent) => e.key === 'Escape' && props.onClose();
        window.addEventListener('keydown', key);
        onCleanup(() => window.removeEventListener('keydown', key));
    });
    return (
        <div class="anim-fade fixed inset-0 z-[70] grid place-items-center bg-black/70 p-3" onClick={props.onClose}>
            <div
                role="dialog"
                aria-modal="true"
                aria-label={props.title}
                class="anim-pop flex max-h-full w-full max-w-3xl flex-col rounded-lg bg-panel"
                onClick={(e) => e.stopPropagation()}
            >
                <h2 class="px-5 pt-4 text-lg font-semibold">{props.title}</h2>
                <div class="min-h-0 flex-1 space-y-3 overflow-y-auto px-5 py-3">{props.children}</div>
                <div class="flex justify-end space-x-2 px-5 pb-4">
                    {props.footer}
                    <button type="button" class="btn" data-nav onClick={props.onClose}>
                        Fermer
                    </button>
                </div>
            </div>
        </div>
    );
}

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
            <div class="mt-1 flex flex-wrap gap-2">
                <For each={props.value}>
                    {(t) => (
                        <button
                            type="button"
                            class="chip focusable"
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
