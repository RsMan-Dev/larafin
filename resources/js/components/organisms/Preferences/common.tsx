import { Show, createSignal } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import type { JSX, Resource } from 'solid-js';
import { userId } from '../../../lib/api';
import { Users_configuration, Users_show } from '../../../api/apis/Users';
import { System_showDisplayPreferences, System_updateDisplayPreferences } from '../../../api/apis/System';
import type { DisplayPreferencesDto, DisplayPrefs, User, UserConfiguration } from '../../../api/types.gen';

export type { DisplayPrefs };
import Alert from '../../atoms/Alert';
import { t } from '../../../lib/i18n';

export type UserConfig = UserConfiguration;

export type UserDto = User;

// Read once and shared by every page (the shell remounts on each visit); a save drops the copy.
let user: Promise<UserDto> | undefined;
let display: Promise<DisplayPrefs> | undefined;
const once = <T,>(p: Promise<T>, drop: () => void) => (p.catch(drop), p);

/** The user; `sent`, the copy the server sent with the page, is kept when none is read yet. */
export const loadUser = (sent?: UserDto): Promise<UserDto> =>
    (user ??= sent ? Promise.resolve(sent) : once(Users_show({ path: { userId: userId() } }), () => (user = undefined)));
export const loadDisplay = (sent?: DisplayPrefs): Promise<DisplayPrefs> =>
    (display ??= sent ? Promise.resolve(sent) : once(
        System_showDisplayPreferences({ path: { displayPreferencesId: 'usersettings' }, query: { client: 'emby' } }),
        () => (display = undefined),
    ));
export const forgetUser = () => (user = undefined);
export const saveUser = (configuration: UserConfig) =>
    Users_configuration({ query: { userId: userId() }, body: configuration }).finally(() => (user = undefined));
export const saveDisplay = (prefs: DisplayPreferencesDto) =>
    System_updateDisplayPreferences({
        path: { displayPreferencesId: 'usersettings' },
        query: { client: 'emby' },
        body: prefs,
    }).finally(() => (display = undefined));

export const languages = (): [string, string][] => [
    ['', t('prefs.options.anyLanguage')],
    ['fra', 'Français'], // i18n-ignore
    ['eng', t('prefs.languages.english')],
    ['jpn', t('prefs.languages.japanese')],
    ['spa', t('prefs.languages.spanish')],
    ['deu', t('prefs.languages.german')],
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
            <div class="form-actions">
                <button type="submit" class="primary" data-nav disabled={busy()}>
                    {t('common.save')}
                </button>
            </div>
            {saved() && (
                <output class="fixed bottom-6 left-1/2 -translate-x-1/2 rounded-lg bg-raised px-5 py-3 text-sm">{t('common.saved')}</output>
            )}
        </form>
    );
}
