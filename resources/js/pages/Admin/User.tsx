import { router, useSearchParams } from '../../lib/inertia';
import { For, Show, createResource, createSignal, type JSX } from 'solid-js';
import { t } from '../../lib/i18n';
import { createStore, unwrap } from 'solid-js/store';
import { Users_password, Users_policy, Users_show, Users_store, Users_update } from '../../api/apis/Users';
import { Localization_parentalRatings } from '../../api/apis/Localization';
import { Dashboard_deviceIndex } from '../../api/apis/Dashboard';
import { Items_views } from '../../api/apis/Items';
import AdminLayout from '../../components/templates/AdminLayout';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import CheckField from '../../components/molecules/CheckField';
import TagInput from '../../components/molecules/TagInput';
import Toast, { flash } from '../../components/atoms/Toast';
import { Images_userDestroy, Images_userStore } from '../../api/apis/Images';
import ImagePicker from '../../components/molecules/ImagePicker';
import type { AccessSchedule, User as AdminUser, UserPolicy } from '../../api/types.gen';

const TABS = [
    ['profile', 'admin.user.tabs.profile'],
    ['access', 'admin.user.tabs.access'],
    ['parental', 'admin.user.tabs.parental'],
    ['password', 'admin.user.tabs.password'],
] as const;

const DAYS: [string, string][] = [
    ['Everyday', 'admin.user.days.everyday'],
    ['Weekdays', 'admin.user.days.weekdays'],
    ['Weekend', 'admin.user.days.weekend'],
    ['Sunday', 'admin.user.days.sunday'],
    ['Monday', 'admin.user.days.monday'],
    ['Tuesday', 'admin.user.days.tuesday'],
    ['Wednesday', 'admin.user.days.wednesday'],
    ['Thursday', 'admin.user.days.thursday'],
    ['Friday', 'admin.user.days.friday'],
    ['Saturday', 'admin.user.days.saturday'],
];

type BoolKey = { [K in keyof UserPolicy]-?: NonNullable<UserPolicy[K]> extends boolean ? K : never }[keyof UserPolicy];
const FLAGS: [BoolKey, string][] = [
    ['EnableRemoteAccess', 'admin.user.flags.remoteAccess'],
    ['EnableMediaPlayback', 'admin.user.flags.media'],
    ['EnableAudioPlaybackTranscoding', 'admin.user.flags.audioTranscoding'],
    ['EnableVideoPlaybackTranscoding', 'admin.user.flags.videoTranscoding'],
    ['EnablePlaybackRemuxing', 'admin.user.flags.remux'],
    ['EnableContentDeletion', 'admin.user.flags.contentDeletion'],
    ['EnableRemoteControlOfOtherUsers', 'admin.user.flags.remoteControl'],
    ['EnableSharedDeviceControl', 'admin.user.flags.sharedDevice'],
];

type SetPolicy = <K extends keyof UserPolicy>(key: K, value: UserPolicy[K]) => void;

function NewUser() {
    const [name, setName] = createSignal('');
    const [password, setPassword] = createSignal('');
    const [error, setError] = createSignal<string | null>(null);
    const [busy, setBusy] = createSignal(false);

    const create = async (e: SubmitEvent) => {
        e.preventDefault();
        setBusy(true);
        setError(null);
        try {
            const user = await Users_store({ body: { Name: name(), Password: password() } });
            router.visit(`/web/admin/users/${user.Id}`);
        } catch (err) {
            setError(message(err));
            setBusy(false);
        }
    };

    return (
        <form onSubmit={create} class="form-grid">
            <Alert text={error()} />
            <label class="form-field">
                {t('common.name')}
                <input value={name()} data-nav onInput={(e) => setName(e.currentTarget.value)} />
            </label>
            <label class="form-field">
                {t('admin.user.password')}
                <input type="password" value={password()} data-nav onInput={(e) => setPassword(e.currentTarget.value)} />
            </label>
            <div class="form-actions">
                <button type="submit" disabled={busy()} data-nav class="primary">
                    {t('admin.user.create')}
                </button>
            </div>
        </form>
    );
}

function Profile(props: { user: AdminUser; policy: UserPolicy; set: SetPolicy; save: (requests: Promise<unknown>[]) => void }) {
    const [name, setName] = createSignal(props.user.Name);
    const num = (key: 'RemoteClientBitrateLimit' | 'LoginAttemptsBeforeLockout' | 'MaxActiveSessions', label: string) => (
        <label class="form-field">
            {label}
            <input type="number" data-nav value={props.policy[key] ?? 0} onInput={(e) => props.set(key, Number(e.currentTarget.value))} />
        </label>
    );
    return (
        <div class="form-grid">
            <div class="wide"><ImagePicker store={(data) => Images_userStore({ query: { userId: props.user.Id }, body: data })} destroy={() => Images_userDestroy({ query: { userId: props.user.Id } })} show={`/Users/${props.user.Id}/Images/Primary`} round empty={!props.user.PrimaryImageTag} /></div>
            <label class="form-field">
                {t('common.name')}
                <input value={name()} data-nav onInput={(e) => setName(e.currentTarget.value)} />
            </label>
            {num('RemoteClientBitrateLimit', t('admin.user.bitrateLimit'))}
            {num('LoginAttemptsBeforeLockout', t('admin.user.loginAttempts'))}
            {num('MaxActiveSessions', t('admin.user.maxSessions'))}
            <div class="form-checks">
                <CheckField label={t('admin.user.allowAdmin')} checked={props.policy.IsAdministrator ?? false} onChange={(v) => props.set('IsAdministrator', v)} />
                <CheckField label={t('admin.user.disable')} checked={props.policy.IsDisabled ?? false} onChange={(v) => props.set('IsDisabled', v)} />
                <For each={FLAGS}>
                    {([key, label]) => <CheckField label={t(label)} checked={props.policy[key] ?? false} onChange={(v) => props.set(key, v)} />}
                </For>
            </div>
            <div class="form-actions">
                <button type="button" class="primary" data-nav
                    onClick={() =>
                        props.save([
                            Users_update({ query: { userId: props.user.Id }, body: { Name: name() } }),
                            Users_policy({ path: { userId: props.user.Id }, body: { ...unwrap(props.policy) } }),
                        ])
                    }
                >{t('common.save')}</button>
            </div>
        </div>
    );
}

function Access(props: { policy: UserPolicy; set: SetPolicy; save: () => void }) {
    const [data] = createResource(() =>
        Promise.all([Items_views(), Dashboard_deviceIndex()]),
    );
    const toggle = (key: 'EnabledFolders' | 'EnabledDevices', id: string, on: boolean) => {
        const list = props.policy[key] ?? [];
        props.set(key, on ? [...list, id] : list.filter((v) => v !== id));
    };
    return (
        <div class="form-grid">
            <div class="form-checks">
                <CheckField label={t('admin.user.enableAllFolders')} checked={props.policy.EnableAllFolders ?? false} onChange={(v) => props.set('EnableAllFolders', v)} />
                <For each={data()?.[0].Items}>
                    {(folder) => (
                        <CheckField
                            label={folder.Name}
                            checked={(props.policy.EnabledFolders ?? []).includes(folder.Id)}
                            disabled={props.policy.EnableAllFolders}
                            onChange={(v) => toggle('EnabledFolders', folder.Id, v)}
                        />
                    )}
                </For>
            </div>
            <div class="form-checks">
                <CheckField label={t('admin.user.enableAllDevices')} checked={props.policy.EnableAllDevices ?? false} onChange={(v) => props.set('EnableAllDevices', v)} />
                <For each={data()?.[1].Items}>
                    {(device) => (
                        <CheckField
                            label={device.CustomName || device.Name}
                            checked={(props.policy.EnabledDevices ?? []).includes(device.Id)}
                            disabled={props.policy.EnableAllDevices}
                            onChange={(v) => toggle('EnabledDevices', device.Id, v)}
                        />
                    )}
                </For>
            </div>
            <div class="form-actions">
                <button type="button" class="primary" data-nav onClick={props.save}>{t('common.save')}</button>
            </div>
        </div>
    );
}

function Parental(props: { user: AdminUser; policy: UserPolicy; set: SetPolicy; save: () => void }) {
    const [ratings] = createResource(() => Localization_parentalRatings());
    const [day, setDay] = createSignal('Everyday');
    const [start, setStart] = createSignal(0);
    const [end, setEnd] = createSignal(24);
    return (
        <div class="form-grid">
            <label class="form-field wide">
                {t('admin.user.maxRating')}
                <select
                    data-nav
                    class="w-full"
                    value={props.policy.MaxParentalRating ?? ''}
                    onChange={(e) => props.set('MaxParentalRating', e.currentTarget.value === '' ? null : Number(e.currentTarget.value))}
                >
                    <option value="">{t('admin.user.noLimit')}</option>
                    <For each={ratings()}>
                        {(r) => <option value={r.Value ?? ''}>{r.Name}</option>}
                    </For>
                </select>
            </label>
            <div class="wide"><TagInput label={t('admin.user.blockUnrated')} values={props.policy.BlockUnratedItems ?? []} onChange={(v) => props.set('BlockUnratedItems', v)} /></div>
            <div class="wide"><TagInput label={t('admin.user.allowedTags')} values={props.policy.AllowedTags ?? []} onChange={(v) => props.set('AllowedTags', v)} /></div>
            <div class="wide"><TagInput label={t('admin.user.blockedTags')} values={props.policy.BlockedTags ?? []} onChange={(v) => props.set('BlockedTags', v)} /></div>
            <h3 class="form-section mt-2">{t('admin.user.schedules')}</h3>
            <For each={props.policy.AccessSchedules ?? []}>
                {(s, i) => (
                    <div class="wide flex items-center space-x-3 text-sm">
                        <span class="flex-1">{t('admin.user.schedule', { day: String(s.DayOfWeek), start: String(s.StartHour), end: String(s.EndHour) })}</span>
                        <button
                            type="button"
                            data-nav
                            aria-label={t('admin.user.removeSchedule')}
                            class="icon"
                            onClick={() => props.set('AccessSchedules', (props.policy.AccessSchedules ?? []).filter((_, j) => j !== i()))}
                        >
                            ×
                        </button>
                    </div>
                )}
            </For>
            <div class="wide flex flex-wrap items-end -ml-3 -mb-3 *:ml-3 *:mb-3">
                <label class="form-field">
                    {t('admin.user.day')}
                    <select data-nav value={day()} onChange={(e) => setDay(e.currentTarget.value)}>
                        <For each={DAYS}>{([d, key]) => <option value={d}>{t(key)}</option>}</For>
                    </select>
                </label>
                <label class="form-field">
                    {t('admin.user.start')}
                    <input type="number" min={0} max={24} data-nav value={start()} onInput={(e) => setStart(Number(e.currentTarget.value))} />
                </label>
                <label class="form-field">
                    {t('admin.user.end')}
                    <input type="number" min={0} max={24} data-nav value={end()} onInput={(e) => setEnd(Number(e.currentTarget.value))} />
                </label>
                <button
                    type="button"
                    data-nav
                    onClick={() => {
                        const next: AccessSchedule = { Id: 0, UserId: props.user.Id, DayOfWeek: day(), StartHour: start(), EndHour: end() };
                        props.set('AccessSchedules', [...(props.policy.AccessSchedules ?? []), next]);
                    }}
                >
                    {t('admin.user.addSchedule')}
                </button>
            </div>
            <div class="form-actions">
                <button type="button" class="primary" data-nav onClick={props.save}>{t('common.save')}</button>
            </div>
        </div>
    );
}

function Password(props: { user: AdminUser; save: (request: Promise<unknown>) => void }) {
    const [pw, setPw] = createSignal('');
    const [confirm, setConfirm] = createSignal('');
    const [error, setError] = createSignal<string | null>(null);
    const send = (newPw: string) => props.save(Users_password({ query: { userId: props.user.Id }, body: { NewPw: newPw } }));
    return (
        <div class="form-grid">
            <Alert text={error()} />
            <label class="form-field">
                {t('admin.user.newPassword')}
                <input type="password" data-nav value={pw()} onInput={(e) => setPw(e.currentTarget.value)} />
            </label>
            <label class="form-field">
                {t('admin.user.confirmPassword')}
                <input type="password" data-nav value={confirm()} onInput={(e) => setConfirm(e.currentTarget.value)} />
            </label>
            <div class="form-actions">
                <button type="button" class="primary" data-nav onClick={() => {
                    if (pw() !== confirm()) return setError(t('admin.user.passwordMismatch'));
                    setError(null);
                    send(pw());
                }}>{t('common.save')}</button>
                <button type="button" data-nav onClick={() => send('')}>
                    {t('admin.user.clearPassword')}
                </button>
            </div>
        </div>
    );
}

function Form(props: { user: AdminUser }) {
    const [policy, setPolicy] = createStore<UserPolicy>({ ...props.user.Policy });
    const [tab, setTab] = createSignal(useSearchParams()().get('tab') ?? 'profile');
    const [toast, setToast] = createSignal<string | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const set: SetPolicy = (key, value) => setPolicy(key, value as never);

    const save = (requests: Promise<unknown>[]) => {
        setError(null);
        Promise.all(requests).then(
            () => flash(setToast, t('common.saved')),
            (e) => setError(message(e)),
        );
    };
    const savePolicy = () => save([Users_policy({ path: { userId: props.user.Id }, body: { ...unwrap(policy) } })]);

    const panes: Record<string, () => JSX.Element> = {
        profile: () => <Profile user={props.user} policy={policy} set={set} save={save} />,
        access: () => <Access policy={policy} set={set} save={savePolicy} />,
        parental: () => <Parental user={props.user} policy={policy} set={set} save={savePolicy} />,
        password: () => <Password user={props.user} save={(r) => save([r])} />,
    };
    return (
        <>
            <Alert text={error()} />
            <nav class="mb-6 flex space-x-2 overflow-x-auto">
                <For each={TABS}>
                    {([key, label]) => (
                        <button
                            type="button"
                            data-nav
                            aria-pressed={tab() === key}
                            class="nav-link shrink-0"
                            onClick={() => setTab(key)}
                        >
                            {t(label)}
                        </button>
                    )}
                </For>
            </nav>
            {panes[tab()]?.()}
            <Toast text={toast()} />
        </>
    );
}

function Edit(props: { id: string }) {
    const [user] = createResource(() => Users_show({ path: { userId: props.id } }));
    return (
        <>
            <Alert text={user.error ? message(user.error) : null} />
            <Show when={user()}>{(loaded) => <Form user={loaded()} />}</Show>
        </>
    );
}

export default function User(props: { id: string }) {
    return (
        <AdminLayout section="users" title={props.id === 'new' ? t('admin.user.newTitle') : t('admin.user.title')}>
            {props.id === 'new' ? <NewUser /> : <Edit id={props.id} />}
        </AdminLayout>
    );
}
