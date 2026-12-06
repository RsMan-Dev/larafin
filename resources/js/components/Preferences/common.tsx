import { For, Show, createSignal } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import type { JSX, Resource } from 'solid-js';
import { api, userId } from '../../api';

export type UserConfig = {
    [key: string]: unknown;
    PlayDefaultAudioTrack: boolean;
    AudioLanguagePreference?: string;
    SubtitleLanguagePreference: string;
    SubtitleMode: string;
    EnableNextEpisodeAutoPlay: boolean;
    HidePlayedInLatest: boolean;
    MyMediaExcludes: string[];
};

export type DisplayPrefs = { CustomPrefs: Record<string, string | null>; [key: string]: unknown };

export type UserDto = { Name: string; PrimaryImageTag?: string; Configuration: UserConfig; Policy: Record<string, unknown> };

// Read once and shared by every page (the shell remounts on each visit); a save drops the copy.
let user: Promise<UserDto> | undefined;
let display: Promise<DisplayPrefs> | undefined;
const once = <T,>(p: Promise<T>, drop: () => void) => (p.catch(drop), p);

export const loadUser = (): Promise<UserDto> => (user ??= once(api<UserDto>(`/Users/${userId()}`), () => (user = undefined)));
export const loadDisplay = (): Promise<DisplayPrefs> =>
    (display ??= once(
        api<DisplayPrefs>('/DisplayPreferences/usersettings', { query: { userId: userId(), client: 'emby' } }),
        () => (display = undefined),
    ));
export const forgetUser = () => (user = undefined);
export const saveUser = (configuration: UserConfig) =>
    api('/Users/Configuration', { method: 'POST', query: { userId: userId() }, body: configuration }).finally(() => (user = undefined));
export const saveDisplay = (prefs: DisplayPrefs) =>
    api('/DisplayPreferences/usersettings', { method: 'POST', query: { userId: userId(), client: 'emby' }, body: prefs }).finally(
        () => (display = undefined),
    );

export const LANGUAGES: [string, string][] = [
    ['', "N'importe quelle langue"],
    ['fra', 'Français'],
    ['eng', 'Anglais'],
    ['jpn', 'Japonais'],
    ['spa', 'Espagnol'],
    ['deu', 'Allemand'],
];

const errorText =(err: unknown) => (err instanceof Error ? err.message : String(err));

export function Alert(props: { message: string }) {
    return <p role="alert" class="rounded-lg bg-red-900/40 px-4 py-3 text-sm text-red-200">{props.message}</p>;
}

/** Shows a red banner on load failure, otherwise renders the children with the loaded data. */
export function Loaded<T>(props: { res: Resource<T>; children: (data: T) => JSX.Element }) {
    return (
        <>
            <Show when={props.res.error}>{(err) => <Alert message={errorText(err())} />}</Show>
            <Show when={!props.res.error && props.res()}>{(data) => props.children(data() as T)}</Show>
        </>
    );
}

/** A form whose submit runs onSave, with a busy state, an error banner and an « Enregistré » toast. */
export function Form(props: { onSave: () => Promise<unknown>; children: JSX.Element }) {
    const [busy, setBusy] = createSignal(false);
    const [error, setError] = createSignal('');
    const [saved, setSaved] = createSignal(false);
    const clearSaved = debounce(() => setSaved(false), 2000);
    const submit = async (e: SubmitEvent) => {
        e.preventDefault();
        setBusy(true);
        setError('');
        setSaved(false);
        try {
            await props.onSave();
            setSaved(true);
            clearSaved();
        } catch (err) {
            setError(errorText(err));
        } finally {
            setBusy(false);
        }
    };
    return (
        <form class="flex flex-col space-y-6" onSubmit={submit}>
            <Show when={error()}>
                <Alert message={error()} />
            </Show>
            {props.children}
            <button type="submit" class="focusable rounded-lg bg-accent py-3 font-semibold text-accent-on" data-nav disabled={busy()}>
                Enregistrer
            </button>
            <Show when={saved()}>
                <output class="fixed bottom-6 left-1/2 -translate-x-1/2 rounded-lg bg-raised px-5 py-3 text-sm">Enregistré</output>
            </Show>
        </form>
    );
}

export function Heading(props: { children: JSX.Element }) {
    return <h2 class="text-xl font-semibold">{props.children}</h2>;
}

export function Select(props: { label: string; value: string; options: [string, string][]; help?: string; onChange: (v: string) => void }) {
    return (
        <label class="flex flex-col space-y-2 text-sm text-soft">
            {props.label}
            <select
                class="focusable rounded-lg bg-raised px-3 py-2.5 text-base text-[#e6e9ef]"
                data-nav
                onChange={(e) => props.onChange(e.currentTarget.value)}
            >
                <For each={props.options}>
                    {([value, text]) => <option value={value} selected={value === props.value}>{text}</option>}
                </For>
            </select>
            <Show when={props.help}>
                <span class="text-muted">{props.help}</span>
            </Show>
        </label>
    );
}

export function Check(props: { label: string; checked: boolean; help?: string; onChange: (v: boolean) => void }) {
    return (
        <label class="flex flex-col space-y-1 text-sm text-soft">
            <span class="flex items-center space-x-3">
                <input
                    type="checkbox"
                    class="focusable h-5 w-5 accent-accent"
                    data-nav
                    checked={props.checked}
                    onChange={(e) => props.onChange(e.currentTarget.checked)}
                />
                {props.label}
            </span>
            <Show when={props.help}>
                <span class="text-muted">{props.help}</span>
            </Show>
        </label>
    );
}
