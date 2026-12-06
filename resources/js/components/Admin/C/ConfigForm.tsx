import { For, Show, createSignal } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import type { Resource } from 'solid-js';
import { api } from '../../../api';

export type Obj = Record<string, any>;
export type Field = {
    key: string;
    label: string;
    kind?: 'bool' | 'number' | 'text' | 'area' | 'list' | 'nums' | 'select';
    options?: [string, string][];
};

type Props = {
    path: string;
    /** Replaces the default POST of the draft to `path`. */
    save?: (draft: Obj) => Promise<unknown>;
    value?: Obj;
    error?: unknown;
    sub?: string;
    fields: Field[];
    onSaved: (next: Obj) => void;
};

const input = 'w-full min-w-0 rounded bg-raised px-3 py-2 outline-none focus:outline-2 focus:outline-accent';
const parts = (text: string, nums: boolean) =>
    text.split(',').map((s) => s.trim()).filter(Boolean).map((s) => (nums ? Number(s) : s));

/** A resource's value, or undefined while loading or failed (reading a failed resource throws). */
export const loaded = <T,>(r: Resource<T>) => (r.error ? undefined : r());

/** A settings form. The whole GET object is sent back on save; only the listed keys the object has are shown. */
export default function ConfigForm(props: Props) {
    return (
        <>
            <Show when={props.error}>
                <p role="alert" class="rounded bg-red-950/60 px-3 py-2 text-sm text-red-200">{String(props.error)}</p>
            </Show>
            <Show when={props.value}>{(value) => <Fields {...props} value={value()} />}</Show>
        </>
    );
}

function Fields(props: Props & { value: Obj }) {
    const [draft, setDraft] = createSignal<Obj>(structuredClone(props.value));
    const [busy, setBusy] = createSignal(false);
    const [saved, setSaved] = createSignal(false);
    const clearSaved = debounce(() => setSaved(false), 2500);
    const [error, setError] = createSignal('');
    const part = () => (props.sub ? (draft()[props.sub] ?? {}) : draft());
    const set = (key: string, v: unknown) =>
        setDraft((d) => (props.sub ? { ...d, [props.sub]: { ...d[props.sub], [key]: v } } : { ...d, [key]: v }));

    const submit = async (e: SubmitEvent) => {
        e.preventDefault();
        setBusy(true);
        setError('');
        try {
            await (props.save ? props.save(draft()) : api(props.path, { method: 'POST', body: draft() }));
            props.onSaved(draft());
            setSaved(true);
            clearSaved();
        } catch (err) {
            setError(`Erreur : ${err}`);
        } finally {
            setBusy(false);
        }
    };

    const control = (f: Field) => {
        const v = () => part()[f.key];
        const kind = f.kind ?? 'text';
        if (kind === 'bool') {
            return (
                <label class="flex items-center space-x-3 py-1">
                    <input type="checkbox" class="h-5 w-5 accent-accent" checked={!!v()} onChange={(e) => set(f.key, e.currentTarget.checked)} />
                    {f.label}
                </label>
            );
        }
        const field =
            kind === 'select' ? (
                <select class={input} onChange={(e) => set(f.key, e.currentTarget.value)}>
                    <For each={f.options}>
                        {([val, text]) => <option value={val} selected={val === v()}>{text}</option>}
                    </For>
                </select>
            ) : kind === 'area' ? (
                <textarea class={input} rows={4} value={v() ?? ''} onInput={(e) => set(f.key, e.currentTarget.value)} />
            ) : kind === 'number' ? (
                <input type="number" class={input} value={v() ?? ''} onChange={(e) => set(f.key, Number(e.currentTarget.value))} />
            ) : kind === 'list' || kind === 'nums' ? (
                <input class={input} value={(v() ?? []).join(', ')} onChange={(e) => set(f.key, parts(e.currentTarget.value, kind === 'nums'))} />
            ) : (
                <input class={input} value={v() ?? ''} onInput={(e) => set(f.key, e.currentTarget.value)} />
            );
        return (
            <label class="grid gap-1">
                <span class="text-sm text-muted">{f.label}</span>
                {field}
            </label>
        );
    };

    return (
        <form class="grid min-w-0 max-w-3xl gap-4" onSubmit={submit}>
            <For each={props.fields}>
                {(f) => <Show when={f.key in part()}>{control(f)}</Show>}
            </For>
            <div class="flex flex-wrap items-center -ml-4 -mb-4 *:ml-4 *:mb-4">
                <button type="submit" disabled={busy()} class="focusable mb-4 rounded bg-accent px-5 py-2 font-medium text-accent-on disabled:opacity-50" data-nav>
                    Sauvegarder
                </button>
                <Show when={error()}>
                    <p role="alert" class="mb-4 rounded bg-red-950/60 px-3 py-2 text-sm text-red-200">{error()}</p>
                </Show>
            </div>
            <Show when={saved()}>
                <p role="status" class="fixed right-6 bottom-6 rounded bg-raised px-4 py-2 shadow-lg">Enregistré</p>
            </Show>
        </form>
    );
}
