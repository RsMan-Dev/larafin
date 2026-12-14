import { For, Show, createResource } from 'solid-js';
import type { JSX } from 'solid-js';
import { createStore } from 'solid-js/store';
import { localKey } from '../../../lib/prefs';
import { Form, Loaded, loadDisplay, loadUser, saveDisplay, saveUser } from './common';
import type { DisplayPrefs, UserDto } from './common';
import CheckField from '../../molecules/CheckField';
import ColorField from '../../molecules/ColorField';
import SelectField from '../../molecules/SelectField';
import TextField from '../../molecules/TextField';

/** Where a setting lives: the user's Configuration, the DisplayPreferences custom values, or this browser only. */
export type Where = 'user' | 'display' | 'local';

export type Field = {
    key: string;
    where: Where;
    type: 'select' | 'check' | 'number' | 'text' | 'color' | 'area' | 'hidden';
    label?: string;
    def?: string | boolean;
    options?: [string, string][];
    help?: string;
    heading?: string;
};

export type State = { get: (key: string) => any; set: (key: string, value: unknown) => void };


function read(f: Field, user: UserDto | null, prefs: DisplayPrefs | null): unknown {
    const config: Record<string, unknown> = { ...user?.Configuration };
    const raw = f.where === 'user' ? config[f.key] : f.where === 'display' ? prefs?.CustomPrefs?.[f.key] : localStorage.getItem(localKey(f.key));
    if (f.type === 'hidden') return raw;
    const value = raw === undefined || raw === null ? f.def ?? '' : raw;
    if (f.type === 'check') return value === true || value === 'true';
    // A stored region tag such as `en-US` shows as its base option `en` when only the base is offered.
    const base = String(value).split('-')[0];
    return f.options && !f.options.some(([v]) => v === String(value)) && f.options.some(([v]) => v === base) ? base : String(value);
}

function Input(props: { field: Field; value: string; onChange: (v: string) => void }) {
    const f = () => props.field;
    return <>{f().type === 'area' ? (
        <label class="form-field wide">
            {f().label}
            <textarea rows="5" data-nav value={props.value} onInput={(e) => props.onChange(e.currentTarget.value)} />
            <Show when={f().help}>
                <small>{f().help}</small>
            </Show>
        </label>
    ) : f().type === 'color' ? (
        <ColorField label={f().label ?? ''} value={props.value} help={f().help} onInput={props.onChange} />
    ) : (
        <TextField label={f().label ?? ''} type={f().type} value={props.value} help={f().help} onInput={props.onChange} />
    )}</>;
}

/** One form for any mix of settings: each field is read from and saved to its own store, only the loaded ones. */
export function FieldsForm(props: { fields: Field[]; extra?: (state: State) => JSX.Element; after?: (state: State) => JSX.Element; onSaved?: (state: State) => void }) {
    const has = (where: Where) => props.fields.some((f) => f.where === where);
    const [res] = createResource(() => Promise.all([has('user') ? loadUser() : null, has('display') ? loadDisplay() : null]));
    return <Loaded res={res}>{([user, prefs]) => <Body fields={props.fields} user={user} prefs={prefs} extra={props.extra} after={props.after} onSaved={props.onSaved} />}</Loaded>;
}

// Consecutive checkboxes share one block; a heading starts a new one.
type Row = Field | Field[];
const rows = (fields: Field[]): Row[] =>
    fields.reduce<Row[]>((acc, f) => {
        const last = acc[acc.length - 1];
        if (f.type !== 'check') acc.push(f);
        else if (Array.isArray(last) && !f.heading) last.push(f);
        else acc.push([f]);
        return acc;
    }, []);

function Body(props: { fields: Field[]; user: UserDto | null; prefs: DisplayPrefs | null; extra?: (s: State) => JSX.Element; after?: (s: State) => JSX.Element; onSaved?: (s: State) => void }) {
    const [values, setValues] = createStore<Record<string, unknown>>(Object.fromEntries(props.fields.map((f) => [f.key, read(f, props.user, props.prefs)])));
    const state: State = { get: (key) => values[key], set: (key, value) => setValues(key, value) };
    const save = async () => {
        const mine = (where: Where) => props.fields.filter((f) => f.where === where);
        for (const f of mine('local')) localStorage.setItem(localKey(f.key), String(values[f.key]));
        const tasks: Promise<unknown>[] = [];
        if (props.user) tasks.push(saveUser({ ...props.user.Configuration, ...Object.fromEntries(mine('user').map((f) => [f.key, values[f.key]])) }));
        if (props.prefs) {
            const custom = Object.fromEntries(mine('display').map((f) => [f.key, String(values[f.key])]));
            tasks.push(saveDisplay({ ...props.prefs, CustomPrefs: { ...props.prefs.CustomPrefs, ...custom } }));
        }
        await Promise.all(tasks);
        props.onSaved?.(state);
    };
    return (
        <Form onSave={save}>
            {props.extra?.(state)}
            <div class="form-grid">
                <For each={rows(props.fields)}>
                    {(row) =>
                        Array.isArray(row) ? (
                            <>
                                <Show when={row[0].heading}>
                                    <h2 class="form-section">{row[0].heading}</h2>
                                </Show>
                                <div class="form-checks">
                                    <For each={row}>
                                        {(f) => <CheckField label={f.label ?? ''} checked={values[f.key] === true} help={f.help} onChange={(v) => setValues(f.key, v)} />}
                                    </For>
                                </div>
                            </>
                        ) : (
                            <>
                                <Show when={row.heading}>
                                    <h2 class="form-section">{row.heading}</h2>
                                </Show>
                                {row.type === 'select' && (
                                    <SelectField label={row.label ?? ''} value={String(values[row.key])} options={row.options ?? []} help={row.help} onChange={(v) => setValues(row.key, v)} />
                                )}
                                {row.type !== 'select' && row.type !== 'hidden' && (
                                    <Input field={row} value={String(values[row.key])} onChange={(v) => setValues(row.key, v)} />
                                )}
                            </>
                        )
                    }
                </For>
            </div>
            {props.after?.(state)}
        </Form>
    );
}
