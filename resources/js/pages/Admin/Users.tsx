import { Link } from 'inertia-adapter-solid';
import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import Confirm from '../../components/Confirm';
import { Banner, message } from '../../components/Admin/B/Notice';
import type { AdminUser } from '../../components/Admin/B/types';
import Icon from '../../components/Icon';

const activity = (date: string | null) => (date ? `Dernière activité ${date.slice(0, 10)}` : 'Jamais connecté');

function Card(props: { user: AdminUser; open: boolean; onMenu: () => void; onDelete: () => void }) {
    const flags = () => [props.user.Policy.IsAdministrator && 'Administrateur', props.user.Policy.IsDisabled && 'Désactivé'];
    return (
        <article class="relative flex flex-col overflow-hidden rounded-lg bg-raised">
            <div class="grid h-36 place-items-center bg-white/5">
                <Icon name="person" size={64} class="text-muted" />
            </div>
            <div class="flex items-start space-x-2 p-3">
                <div class="min-w-0 flex-1">
                    <Link href={`/web/admin/users/${props.user.Id}`} data-nav class="focusable block truncate rounded font-medium">
                        {props.user.Name}
                    </Link>
                    <p class="text-sm text-muted">{activity(props.user.LastActivityDate)}</p>
                    <Show when={flags().some(Boolean)}>
                        <p class="text-sm text-accent">{flags().filter(Boolean).join(' · ')}</p>
                    </Show>
                </div>
                <button
                    type="button"
                    data-nav
                    class="focusable grid h-9 w-9 shrink-0 place-items-center rounded-full hover:bg-white/10"
                    aria-label={`Options de ${props.user.Name}`}
                    aria-expanded={props.open}
                    onClick={props.onMenu}
                >
                    <Icon name="more_vert" />
                </button>
            </div>
            <Show when={props.open}>
                <div class="absolute right-3 bottom-16 z-10 flex flex-col overflow-hidden rounded-lg bg-panel py-1 shadow-lg">
                    <Link href={`/web/admin/users/${props.user.Id}`} data-nav class="focusable px-4 py-2 text-sm hover:bg-white/10">
                        Modifier
                    </Link>
                    <Link href={`/web/admin/users/${props.user.Id}?tab=access`} data-nav class="focusable px-4 py-2 text-sm hover:bg-white/10">
                        Accès
                    </Link>
                    <button type="button" data-nav class="focusable px-4 py-2 text-left text-sm text-red-400 hover:bg-white/10" onClick={props.onDelete}>
                        Supprimer
                    </button>
                </div>
            </Show>
        </article>
    );
}

export default function Users() {
    const [users, { mutate }] = createResource(() => api<AdminUser[]>('/Users'));
    const [open, setOpen] = createSignal<string | null>(null);
    const [doomed, setDoomed] = createSignal<AdminUser | null>(null);
    const [error, setError] = createSignal<string | null>(null);

    const remove = async (user: AdminUser) => {
        setDoomed(null);
        try {
            await api(`/Users/${user.Id}`, { method: 'DELETE' });
            mutate(users()?.filter((u) => u.Id !== user.Id));
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <AdminLayout section="users" title="Utilisateurs">
            <Banner error={error() ?? (users.error ? message(users.error) : null)} />
            <Link href="/web/admin/users/new" data-nav aria-label="Nouvel utilisateur" class="focusable mb-6 grid h-10 w-10 place-items-center rounded-full bg-raised">
                <Icon name="add" />
            </Link>
            <div class="grid grid-cols-[repeat(auto-fill,minmax(14rem,1fr))] gap-4">
                <For each={users()}>
                    {(user) => (
                        <Card
                            user={user}
                            open={open() === user.Id}
                            onMenu={() => setOpen(open() === user.Id ? null : user.Id)}
                            onDelete={() => {
                                setOpen(null);
                                setDoomed(user);
                            }}
                        />
                    )}
                </For>
            </div>
            <Show when={doomed()}>
                {(user) => (
                    <Confirm
                        title="Confirmation"
                        text={`Supprimer l'utilisateur ${user().Name} ?`}
                        action="Supprimer"
                        onConfirm={() => remove(user())}
                        onClose={() => setDoomed(null)}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
