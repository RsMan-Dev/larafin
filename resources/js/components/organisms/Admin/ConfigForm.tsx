import { For, Show, createSignal } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import type { Resource } from 'solid-js';
import Alert from '../../atoms/Alert';
import CheckField from '../../molecules/CheckField';
import { t } from '../../../lib/i18n';

export type Obj = Record<string, any>;
export type Field = {
    key: string;
    label: string;
    kind?: 'bool' | 'number' | 'text' | 'area' | 'list' | 'nums' | 'select';
    options?: [string, string][];
};

type Props = {
    save: (draft: Obj) => Promise<unknown>;
    value?: Obj;
    error?: unknown;
    sub?: string;
    fields: Field[];
    onSaved: (next: Obj) => void;
};

/** A resource's value, or undefined while loading or failed (reading a failed resource throws). */
export const loaded = <T,>(r: Resource<T>) => (r.error ? undefined : r());

/** A settings form. The whole GET object is sent back on save; only the listed keys the object has are shown. */
export default function ConfigForm(props: Props) {
    return (
        <>
            <Alert text={props.error ? String(props.error) : null} />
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
            await props.save(draft());
            props.onSaved(draft());
            setSaved(true);
            clearSaved();
        } catch (err) {
            setError(t('adminui.config.error', { message: String(err) }));
        } finally {
            setBusy(false);
        }
    };

    const control = (f: Field) => {
        const v = () => part()[f.key];
        const kind = f.kind ?? 'text';
        if (kind === 'bool') {
            return (
                <CheckField label={f.label} checked={!!v()} onChange={(c) => set(f.key, c)} />
            );
        }
        const field =
            kind === 'select' ? (
                <select class="w-full min-w-0" onChange={(e) => set(f.key, e.currentTarget.value)}>
                    <For each={f.options}>
                        {([val, text]) => <option value={val} selected={val === v()}>{text}</option>}
                    </For>
                </select>
            ) : kind === 'area' ? (
                <textarea class="w-full min-w-0" rows={4} value={v() ?? ''} onInput={(e) => set(f.key, e.currentTarget.value)} />
            ) : kind === 'number' ? (
                <input type="number" class="w-full min-w-0" value={v() ?? ''} onChange={(e) => set(f.key, Number(e.currentTarget.value))} />
            ) : kind === 'list' || kind === 'nums' ? (
                <input class="w-full min-w-0" value={(v() ?? []).join(', ')} onChange={(e) => set(f.key, e.currentTarget.value.split(',').map((s) => s.trim()).filter(Boolean).map((s) => (kind === 'nums' ? Number(s) : s)))} />
            ) : (
                <input class="w-full min-w-0" value={v() ?? ''} onInput={(e) => set(f.key, e.currentTarget.value)} />
            );
        return (
            <label class={kind === 'area' || kind === 'list' || kind === 'nums' ? 'grid gap-1 wide' : 'grid gap-1'}>
                <span class="text-sm text-muted">{f.label}</span>
                {field}
            </label>
        );
    };

    return (
        <form class="form-grid min-w-0 max-w-3xl" onSubmit={submit}>
            <For each={props.fields}>
                {(f) => <Show when={f.key in part()}>{control(f)}</Show>}
            </For>
            <div class="wide flex flex-wrap items-center -ml-4 -mb-4 *:ml-4 *:mb-4">
                <button type="submit" disabled={busy()} class="primary mb-4" data-nav>
                    {t('adminui.config.save')}
                </button>
                <Alert text={error()} />
            </div>
            {saved() && <p role="status" class="fixed right-6 bottom-6 rounded bg-raised px-4 py-2 shadow-lg">{t('common.saved')}</p>}
        </form>
    );
}
