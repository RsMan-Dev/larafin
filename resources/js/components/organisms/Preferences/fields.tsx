import { For, Show, createResource } from 'solid-js';
import type { JSX } from 'solid-js';
import { createStore } from 'solid-js/store';
import { userId } from '../../../api';
import { Form, Loaded, loadDisplay, loadUser, saveDisplay, saveUser } from './common';
import type { DisplayPrefs, UserDto } from './common';
import CheckField from '../../molecules/CheckField';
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

const localKey = (key: string) => `larafin-${userId()}-${key}`;

/** A browser-local setting (the part of the reference that never leaves the device), as a string. */
export const localPref = (key: string, def = ''): string => localStorage.getItem(localKey(key)) ?? def;

function read(f: Field, user: UserDto | null, prefs: DisplayPrefs | null): unknown {
    const raw = f.where === 'user' ? user?.Configuration[f.key] : f.where === 'display' ? prefs?.CustomPrefs[f.key] : localStorage.getItem(localKey(f.key));
    if (f.type === 'hidden') return raw;
    const value = raw === undefined || raw === null ? f.def ?? '' : raw;
    return f.type === 'check' ? value === true || value === 'true' : String(value);
}

function Input(props: { field: Field; value: string; onChange: (v: string) => void }) {
    const f = () => props.field;
    return (
        <Show
            when={f().type === 'area' || f().type === 'color'}
            fallback={<TextField label={f().label ?? ''} type={f().type} value={props.value} help={f().help} onInput={props.onChange} />}
        >
            <label class="stack text-sm text-soft">
                {f().label}
                <Show
                    when={f().type === 'area'}
                    fallback={<input class="field h-10 w-20" type="color" data-nav value={props.value} onInput={(e) => props.onChange(e.currentTarget.value)} />}
                >
                    <textarea rows="5" data-nav value={props.value} onInput={(e) => props.onChange(e.currentTarget.value)} />
                </Show>
                <Show when={f().help}>
                    <span class="text-muted">{f().help}</span>
                </Show>
            </label>
        </Show>
    );
}

/** One form for any mix of settings: each field is read from and saved to its own store, only the loaded ones. */
export function FieldsForm(props: { fields: Field[]; extra?: (state: State) => JSX.Element; after?: (state: State) => JSX.Element; onSaved?: () => void }) {
    const has = (where: Where) => props.fields.some((f) => f.where === where);
    const [res] = createResource(() => Promise.all([has('user') ? loadUser() : null, has('display') ? loadDisplay() : null]));
    return <Loaded res={res}>{([user, prefs]) => <Body fields={props.fields} user={user} prefs={prefs} extra={props.extra} after={props.after} onSaved={props.onSaved} />}</Loaded>;
}

function Body(props: { fields: Field[]; user: UserDto | null; prefs: DisplayPrefs | null; extra?: (s: State) => JSX.Element; after?: (s: State) => JSX.Element; onSaved?: () => void }) {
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
        props.onSaved?.();
    };
    return (
        <Form onSave={save}>
            {props.extra?.(state)}
            <For each={props.fields}>
                {(f) => (
                    <>
                        <Show when={f.heading}>
                            <h2 class="text-xl font-semibold">{f.heading}</h2>
                        </Show>
                        <Show when={f.type === 'select'}>
                            <SelectField label={f.label ?? ''} value={String(values[f.key])} options={f.options ?? []} help={f.help} onChange={(v) => setValues(f.key, v)} />
                        </Show>
                        <Show when={f.type === 'check'}>
                            <CheckField label={f.label ?? ''} checked={values[f.key] === true} help={f.help} onChange={(v) => setValues(f.key, v)} />
                        </Show>
                        <Show when={f.type !== 'select' && f.type !== 'check' && f.type !== 'hidden'}>
                            <Input field={f} value={String(values[f.key])} onChange={(v) => setValues(f.key, v)} />
                        </Show>
                    </>
                )}
            </For>
            {props.after?.(state)}
        </Form>
    );
}
