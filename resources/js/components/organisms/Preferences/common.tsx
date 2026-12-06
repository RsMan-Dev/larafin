import { Show, createSignal } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import type { JSX, Resource } from 'solid-js';
import { api, userId } from '../../../lib/api';
import { Users_configuration } from '../../../api/apis/Users';
import Alert from '../../atoms/Alert';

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
    Users_configuration({ query: { user_id: userId() }, body: configuration }).finally(() => (user = undefined));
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

/** Shows a red banner on load failure, otherwise renders the children with the loaded data. */
export function Loaded<T>(props: { res: Resource<T>; children: (data: T) => JSX.Element }) {
    return (
        <>
            <Show when={props.res.error}>{(err) => <Alert text={errorText(err())} />}</Show>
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
                <Alert text={error()} />
            </Show>
            {props.children}
            <button type="submit" class="primary" data-nav disabled={busy()}>
                Enregistrer
            </button>
            <Show when={saved()}>
                <output class="fixed bottom-6 left-1/2 -translate-x-1/2 rounded-lg bg-raised px-5 py-3 text-sm">Enregistré</output>
            </Show>
        </form>
    );
}
