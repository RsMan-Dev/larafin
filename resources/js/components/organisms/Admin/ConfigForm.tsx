import { For, Show, createMemo, createSignal } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import type { Resource } from 'solid-js';
import Alert from '../../atoms/Alert';
import CheckField from '../../molecules/CheckField';
import { t } from '../../../lib/i18n';

export type Obj = Record<string, any>;
export type Field = {
    key: string;
    label: string;
    kind?: 'bool' | 'number' | 'text' | 'secret' | 'area' | 'list' | 'nums' | 'select' | 'section';
    options?: [string, string][];
    wide?: boolean;
    hint?: string;
    /** The number that means "automatic" or "unlimited": shown empty with `placeholder`, sent back when the field is cleared. */
    empty?: number;
    placeholder?: string;
    /** A saved secret: a button erases it, sent as `clear` on save. */
    clearable?: boolean;
};

type Props = {
    save: (draft: Obj, clear: string[]) => Promise<unknown>;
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

type Block = Field | Field[];
/** Consecutive checkboxes gather in one `.form-checks` block, which takes a full row. */
const blocks = (list: Field[]) => {
    const out: Block[] = [];
    for (const f of list) {
        const last = out[out.length - 1];
        if (f.kind !== 'bool') out.push(f);
        else if (Array.isArray(last)) last.push(f);
        else out.push([f]);
    }
    return out;
};

function Fields(props: Props & { value: Obj }) {
    const [draft, setDraft] = createSignal<Obj>(structuredClone(props.value));
    const [busy, setBusy] = createSignal(false);
    const [saved, setSaved] = createSignal(false);
    const clearSaved = debounce(() => setSaved(false), 2500);
    const [error, setError] = createSignal('');
    const [cleared, setCleared] = createSignal<string[]>([]);
    const part = () => (props.sub ? (draft()[props.sub] ?? {}) : draft());
    const set = (key: string, v: unknown) =>
        setDraft((d) => (props.sub ? { ...d, [props.sub]: { ...d[props.sub], [key]: v } } : { ...d, [key]: v }));
    // A section title shows only when a field follows it before the next title: a field the object lacks hides with its title.
    const shown = createMemo(() => {
        const list = props.fields.filter((f) => f.kind === 'section' || f.key in part());
        return blocks(list.filter((f, i) => f.kind !== 'section' || (list[i + 1] !== undefined && list[i + 1].kind !== 'section')));
    });

    const submit = async (e: SubmitEvent) => {
        e.preventDefault();
        setBusy(true);
        setError('');
        try {
            await props.save(draft(), cleared());
            setCleared([]);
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
                <CheckField label={f.label} help={f.hint} checked={!!v()} onChange={(c) => set(f.key, c)} />
            );
        }
        const field =
            kind === 'select' ? (
                <select class="w-full min-w-0" data-nav onChange={(e) => set(f.key, e.currentTarget.value)}>
                    <For each={f.options}>
                        {([val, text]) => <option value={val} selected={val === v()}>{text}</option>}
                    </For>
                </select>
            ) : kind === 'area' ? (
                <textarea class="w-full min-w-0" data-nav rows={4} value={v() ?? ''} onInput={(e) => set(f.key, e.currentTarget.value)} />
            ) : kind === 'number' ? (
                <input
                    type="number"
                    class="w-full min-w-0"
                    data-nav
                    placeholder={f.placeholder}
                    value={v() == null || v() === f.empty ? '' : v()}
                    onChange={(e) => set(f.key, e.currentTarget.value === '' ? (f.empty ?? null) : Number(e.currentTarget.value))}
                />
            ) : kind === 'secret' ? (
                <div class="flex gap-2">
                    <input type="password" autocomplete="off" class="w-full min-w-0" data-nav placeholder={f.placeholder} value={v() ?? ''} onInput={(e) => (set(f.key, e.currentTarget.value), setCleared((c) => c.filter((k) => k !== f.key)))} />
                    <Show when={f.clearable && !cleared().includes(f.key)}>
                        <button type="button" class="btn" data-nav onClick={() => (set(f.key, ''), setCleared((c) => [...c, f.key]))}>
                            {t('admin.extensions.clear')}
                        </button>
                    </Show>
                </div>
            ) : kind === 'list' || kind === 'nums' ? (
                <input class="w-full min-w-0" data-nav value={(v() ?? []).join(', ')} onChange={(e) => set(f.key, e.currentTarget.value.split(',').map((s) => s.trim()).filter(Boolean).map((s) => (kind === 'nums' ? Number(s) : s)))} />
            ) : (
                <input class="w-full min-w-0" data-nav value={v() ?? ''} onInput={(e) => set(f.key, e.currentTarget.value)} />
            );
        return (
            <label class={f.wide || kind === 'area' || kind === 'list' || kind === 'nums' ? 'form-field wide' : 'form-field'}>
                {f.label}
                {field}
                <Show when={f.hint}>
                    <small>{f.hint}</small>
                </Show>
            </label>
        );
    };

    return (
        <form class="form-grid min-w-0" onSubmit={submit}>
            <For each={shown()}>
                {(b) =>
                    Array.isArray(b) ? (
                        <div class="form-checks">{b.map(control)}</div>
                    ) : b.kind === 'section' ? (
                        <h3 class="form-section">{b.label}</h3>
                    ) : (
                        control(b)
                    )
                }
            </For>
            <div class="form-actions">
                <button type="submit" disabled={busy()} class="primary" data-nav>
                    {t('adminui.config.save')}
                </button>
                <Alert text={error()} />
            </div>
            {saved() && <p role="status" class="fixed right-6 bottom-6 rounded bg-raised px-4 py-2 shadow-lg">{t('common.saved')}</p>}
        </form>
    );
}
