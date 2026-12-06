import { router } from 'inertia-adapter-solid';
import { For, Match, Show, Switch, createResource, createSignal } from 'solid-js';
import { createStore, unwrap } from 'solid-js/store';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import { Check, Input, Save, Tags } from '../../components/Admin/B/Field';
import ImagePicker from '../../components/Admin/D/ImagePicker';
import { Banner, Toast, flash, message } from '../../components/Admin/B/Notice';
import type { AdminUser, BoolKey, Paged, Policy, Schedule } from '../../components/Admin/B/types';

const TABS = [
    ['profile', 'Profil'],
    ['access', 'Accès'],
    ['parental', 'Contrôle parental'],
    ['password', 'Mot de passe'],
] as const;

const DAYS = ['Everyday', 'Weekdays', 'Weekend', 'Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];

const FLAGS: [BoolKey, string][] = [
    ['EnableRemoteAccess', 'Autoriser les connexions distantes à ce serveur'],
    ['EnableMediaPlayback', 'Autoriser la lecture de média'],
    ['EnableAudioPlaybackTranscoding', 'Permettre la lecture audio nécessitant un transcodage'],
    ['EnableVideoPlaybackTranscoding', 'Permettre la lecture vidéo nécessitant un transcodage'],
    ['EnablePlaybackRemuxing', 'Permettre la lecture avec remuxage'],
    ['EnableContentDeletion', 'Autoriser la suppression de contenu'],
    ['EnableRemoteControlOfOtherUsers', 'Autoriser le contrôle des autres utilisateurs'],
    ['EnableSharedDeviceControl', 'Autoriser le contrôle des appareils partagés'],
];

type Named = { Id: string; Name: string; CustomName?: string | null };
type Rating = { Name: string; Value?: number | null };
type SetPolicy = <K extends keyof Policy>(key: K, value: Policy[K]) => void;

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
            const user = await api<AdminUser>('/Users/New', { method: 'POST', body: { Name: name(), Password: password() } });
            router.visit(`/web/admin/users/${user.Id}`);
        } catch (err) {
            setError(message(err));
            setBusy(false);
        }
    };

    return (
        <form onSubmit={create} class="flex max-w-md flex-col space-y-4">
            <Banner error={error()} />
            <Input label="Nom" value={name()} onInput={(v) => setName(v)} />
            <Input label="Mot de passe" type="password" value={password()} onInput={(v) => setPassword(v)} />
            <button
                type="submit"
                disabled={busy()}
                data-nav
                class="focusable mt-2 self-start rounded-full bg-accent px-6 py-2 font-medium text-accent-on"
            >
                Créer
            </button>
        </form>
    );
}

function Profile(props: { user: AdminUser; policy: Policy; set: SetPolicy; save: (requests: Promise<unknown>[]) => void }) {
    const [name, setName] = createSignal(props.user.Name);
    const num = (key: 'RemoteClientBitrateLimit' | 'LoginAttemptsBeforeLockout' | 'MaxActiveSessions', label: string) => (
        <Input label={label} type="number" value={props.policy[key]} onInput={(v) => props.set(key, Number(v))} />
    );
    return (
        <div class="flex max-w-2xl flex-col space-y-3">
            <ImagePicker path={`/UserImage?userId=${props.user.Id}`} show={`/Users/${props.user.Id}/Images/Primary`} round empty={!props.user.PrimaryImageTag} />
            <Input label="Nom" value={name()} onInput={(v) => setName(v)} />
            <Check label="Autoriser la gestion du serveur à cet utilisateur" checked={props.policy.IsAdministrator} onChange={(v) => props.set('IsAdministrator', v)} />
            <Check label="Désactiver cet utilisateur" checked={props.policy.IsDisabled} onChange={(v) => props.set('IsDisabled', v)} />
            <For each={FLAGS}>
                {([key, label]) => <Check label={label} checked={props.policy[key]} onChange={(v) => props.set(key, v)} />}
            </For>
            {num('RemoteClientBitrateLimit', 'Débit maximal des clients distants (bit/s, 0 = illimité)')}
            {num('LoginAttemptsBeforeLockout', 'Tentatives de connexion avant verrouillage (-1 = jamais)')}
            {num('MaxActiveSessions', 'Sessions actives maximum (0 = illimité)')}
            <Save
                onClick={() =>
                    props.save([
                        api('/Users', { method: 'POST', query: { userId: props.user.Id }, body: { Name: name() } }),
                        api(`/Users/${props.user.Id}/Policy`, { method: 'POST', body: { ...unwrap(props.policy) } }),
                    ])
                }
            />
        </div>
    );
}

function Access(props: { policy: Policy; set: SetPolicy; save: () => void }) {
    const [data] = createResource(() =>
        Promise.all([api<Paged<Named>>('/Library/MediaFolders'), api<Paged<Named>>('/Devices')]),
    );
    const toggle = (key: 'EnabledFolders' | 'EnabledDevices', id: string, on: boolean) => {
        const list = props.policy[key];
        props.set(key, on ? [...list, id] : list.filter((v) => v !== id));
    };
    return (
        <div class="flex max-w-2xl flex-col space-y-3">
            <Check label="Activer tous les dossiers multimédias" checked={props.policy.EnableAllFolders} onChange={(v) => props.set('EnableAllFolders', v)} />
            <For each={data()?.[0].Items}>
                {(folder) => (
                    <Check
                        label={folder.Name}
                        checked={props.policy.EnabledFolders.includes(folder.Id)}
                        disabled={props.policy.EnableAllFolders}
                        onChange={(v) => toggle('EnabledFolders', folder.Id, v)}
                    />
                )}
            </For>
            <Check label="Activer tous les appareils" checked={props.policy.EnableAllDevices} onChange={(v) => props.set('EnableAllDevices', v)} />
            <For each={data()?.[1].Items}>
                {(device) => (
                    <Check
                        label={device.CustomName || device.Name}
                        checked={props.policy.EnabledDevices.includes(device.Id)}
                        disabled={props.policy.EnableAllDevices}
                        onChange={(v) => toggle('EnabledDevices', device.Id, v)}
                    />
                )}
            </For>
            <Save onClick={props.save} />
        </div>
    );
}

function Parental(props: { user: AdminUser; policy: Policy; set: SetPolicy; save: () => void }) {
    const [ratings] = createResource(() => api<Rating[]>('/Localization/ParentalRatings'));
    const [day, setDay] = createSignal('Everyday');
    const [start, setStart] = createSignal(0);
    const [end, setEnd] = createSignal(24);
    const addSchedule = () => {
        const next: Schedule = { Id: 0, UserId: props.user.Id, DayOfWeek: day(), StartHour: start(), EndHour: end() };
        props.set('AccessSchedules', [...props.policy.AccessSchedules, next]);
    };
    return (
        <div class="flex max-w-2xl flex-col space-y-4">
            <label class="flex flex-col space-y-2 text-sm text-muted">
                Classification maximale
                <select
                    data-nav
                    class="focusable w-full rounded-md bg-raised px-3 py-2 text-[#e6e9ef]"
                    value={props.policy.MaxParentalRating ?? ''}
                    onChange={(e) => props.set('MaxParentalRating', e.currentTarget.value === '' ? null : Number(e.currentTarget.value))}
                >
                    <option value="">Aucune limite</option>
                    <For each={ratings()}>
                        {(r) => <option value={r.Value ?? ''}>{r.Name}</option>}
                    </For>
                </select>
            </label>
            <Tags label="Types non classés bloqués" values={props.policy.BlockUnratedItems} onChange={(v) => props.set('BlockUnratedItems', v)} />
            <Tags label="Tags autorisés" values={props.policy.AllowedTags} onChange={(v) => props.set('AllowedTags', v)} />
            <Tags label="Tags bloqués" values={props.policy.BlockedTags} onChange={(v) => props.set('BlockedTags', v)} />
            <h3 class="mt-2 text-lg">Plages horaires</h3>
            <For each={props.policy.AccessSchedules}>
                {(s, i) => (
                    <div class="flex items-center space-x-3 text-sm">
                        <span class="flex-1">{`${s.DayOfWeek} de ${s.StartHour} h à ${s.EndHour} h`}</span>
                        <button
                            type="button"
                            data-nav
                            aria-label="Retirer la plage"
                            class="focusable grid h-9 w-9 place-items-center rounded-full hover:bg-white/10"
                            onClick={() => props.set('AccessSchedules', props.policy.AccessSchedules.filter((_, j) => j !== i()))}
                        >
                            ×
                        </button>
                    </div>
                )}
            </For>
            <div class="flex flex-wrap items-end -ml-3 -mb-3 *:ml-3 *:mb-3">
                <label class="flex flex-col space-y-2 text-sm text-muted">
                    Jour
                    <select data-nav class="focusable rounded-md bg-raised px-3 py-2 text-[#e6e9ef]" value={day()} onChange={(e) => setDay(e.currentTarget.value)}>
                        <For each={DAYS}>{(d) => <option value={d}>{d}</option>}</For>
                    </select>
                </label>
                <Input label="Début (h)" type="number" min={0} max={24} value={start()} onInput={(v) => setStart(Number(v))} />
                <Input label="Fin (h)" type="number" min={0} max={24} value={end()} onInput={(v) => setEnd(Number(v))} />
                <button type="button" data-nav class="focusable rounded-full bg-white/10 px-4 py-2" onClick={addSchedule}>
                    Ajouter la plage
                </button>
            </div>
            <Save onClick={props.save} />
        </div>
    );
}

function Password(props: { user: AdminUser; save: (request: Promise<unknown>) => void }) {
    const [pw, setPw] = createSignal('');
    const [confirm, setConfirm] = createSignal('');
    const [error, setError] = createSignal<string | null>(null);
    const send = (newPw: string) => props.save(api('/Users/Password', { method: 'POST', query: { userId: props.user.Id }, body: { NewPw: newPw } }));
    const put = () => {
        if (pw() !== confirm()) return setError('Les deux mots de passe ne correspondent pas.');
        setError(null);
        send(pw());
    };
    return (
        <div class="flex max-w-md flex-col space-y-3">
            <Banner error={error()} />
            <Input label="Nouveau mot de passe" type="password" value={pw()} onInput={(v) => setPw(v)} />
            <Input label="Confirmation" type="password" value={confirm()} onInput={(v) => setConfirm(v)} />
            <div class="flex space-x-2">
                <Save onClick={put} />
                <button type="button" data-nav class="focusable mt-4 rounded-full bg-white/10 px-6 py-2" onClick={() => send('')}>
                    Vider le mot de passe
                </button>
            </div>
        </div>
    );
}

function Form(props: { user: AdminUser }) {
    const [policy, setPolicy] = createStore<Policy>({ ...props.user.Policy });
    const [tab, setTab] = createSignal(new URLSearchParams(location.search).get('tab') ?? 'profile');
    const [toast, setToast] = createSignal<string | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const set: SetPolicy = (key, value) => setPolicy(key, value as never);

    const save = (requests: Promise<unknown>[]) => {
        setError(null);
        Promise.all(requests).then(
            () => flash(setToast, 'Enregistré'),
            (e) => setError(message(e)),
        );
    };
    const savePolicy = () => save([api(`/Users/${props.user.Id}/Policy`, { method: 'POST', body: { ...unwrap(policy) } })]);

    return (
        <>
            <Banner error={error()} />
            <nav class="mb-6 flex space-x-2 overflow-x-auto">
                <For each={TABS}>
                    {([key, label]) => (
                        <button
                            type="button"
                            data-nav
                            aria-current={tab() === key ? 'page' : undefined}
                            class={`focusable shrink-0 rounded-full px-4 py-1.5 text-sm ${tab() === key ? 'bg-soft text-ink' : 'bg-white/5 text-soft'}`}
                            onClick={() => setTab(key)}
                        >
                            {label}
                        </button>
                    )}
                </For>
            </nav>
            <Switch>
                <Match when={tab() === 'profile'}>
                    <Profile user={props.user} policy={policy} set={set} save={save} />
                </Match>
                <Match when={tab() === 'access'}>
                    <Access policy={policy} set={set} save={savePolicy} />
                </Match>
                <Match when={tab() === 'parental'}>
                    <Parental user={props.user} policy={policy} set={set} save={savePolicy} />
                </Match>
                <Match when={tab() === 'password'}>
                    <Password user={props.user} save={(r) => save([r])} />
                </Match>
            </Switch>
            <Toast text={toast()} />
        </>
    );
}

function Edit(props: { id: string }) {
    const [user] = createResource(() => api<AdminUser>(`/Users/${props.id}`));
    return (
        <>
            <Banner error={user.error ? message(user.error) : null} />
            <Show when={user()}>{(loaded) => <Form user={loaded()} />}</Show>
        </>
    );
}

export default function User(props: { id: string }) {
    return (
        <AdminLayout section="users" title={props.id === 'new' ? 'Nouvel utilisateur' : 'Utilisateur'}>
            <Show when={props.id === 'new'} fallback={<Edit id={props.id} />}>
                <NewUser />
            </Show>
        </AdminLayout>
    );
}
