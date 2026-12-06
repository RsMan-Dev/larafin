import { Link } from '../../lib/inertia';
import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../lib/api';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import type { AdminUser } from '../../components/organisms/Admin/types';
import Icon from '../../components/atoms/Icon';

const activity = (date: string | null) => (date ? `Dernière activité ${date.slice(0, 10)}` : 'Jamais connecté');

function Card(props: { user: AdminUser; open: boolean; onMenu: () => void; onDelete: () => void }) {
    const flags = () => [props.user.Policy.IsAdministrator && 'Administrateur', props.user.Policy.IsDisabled && 'Désactivé'];
    return (
        <article class="surface relative flex flex-col overflow-hidden">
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
                    class="icon"
                    aria-label={`Options de ${props.user.Name}`}
                    aria-expanded={props.open}
                    onClick={props.onMenu}
                >
                    <Icon name="more_vert" />
                </button>
            </div>
            <Show when={props.open}>
                <div class="popover absolute right-3 bottom-16 z-10 flex flex-col overflow-hidden">
                    <Link href={`/web/admin/users/${props.user.Id}`} data-nav class="menu-item">
                        Modifier
                    </Link>
                    <Link href={`/web/admin/users/${props.user.Id}?tab=access`} data-nav class="menu-item">
                        Accès
                    </Link>
                    <button type="button" data-nav class="menu-item text-red-400" onClick={props.onDelete}>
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
            <Alert text={error() ?? (users.error ? message(users.error) : null)} />
            <Link href="/web/admin/users/new" data-nav aria-label="Nouvel utilisateur" class="btn icon mb-6">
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
