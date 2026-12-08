import { Link } from '../../lib/inertia';
import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Users_destroy, Users_index } from '../../api/apis/Users';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import type { User } from '../../api/types.gen';
import Icon from '../../components/atoms/Icon';

function Card(props: { user: User; open: boolean; onMenu: () => void; onDelete: () => void }) {
    const flags = () => [props.user.Policy.IsAdministrator && t('admin.users.administrator'), props.user.Policy.IsDisabled && t('admin.users.disabled')];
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
                    <p class="text-sm text-muted">{props.user.LastActivityDate ? t('admin.users.lastActivity', { date: props.user.LastActivityDate.slice(0, 10) }) : t('admin.users.neverLoggedIn')}</p>
                    {flags().some(Boolean) && <p class="text-sm text-accent">{flags().filter(Boolean).join(' · ')}</p>}
                </div>
                <button
                    type="button"
                    data-nav
                    class="icon"
                    aria-label={t('admin.users.options', { name: String(props.user.Name) })}
                    aria-expanded={props.open}
                    onClick={props.onMenu}
                >
                    <Icon name="more_vert" />
                </button>
            </div>
            {props.open && (
                <div class="popover absolute right-3 bottom-16 z-10 flex flex-col overflow-hidden">
                    <Link href={`/web/admin/users/${props.user.Id}`} data-nav class="menu-item">
                        {t('common.edit')}
                    </Link>
                    <Link href={`/web/admin/users/${props.user.Id}?tab=access`} data-nav class="menu-item">
                        {t('admin.users.access')}
                    </Link>
                    <button type="button" data-nav class="menu-item text-red-400" onClick={props.onDelete}>
                        {t('common.delete')}
                    </button>
                </div>
            )}
        </article>
    );
}

export default function Users() {
    const [users, { mutate }] = createResource(() => Users_index());
    const [open, setOpen] = createSignal<string | null>(null);
    const [doomed, setDoomed] = createSignal<User | null>(null);
    const [error, setError] = createSignal<string | null>(null);

    const remove = async (user: User) => {
        setDoomed(null);
        try {
            await Users_destroy({ path: { userId: user.Id } });
            mutate(users()?.filter((u) => u.Id !== user.Id));
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <AdminLayout section="users" title={t('admin.users.title')}>
            <Alert text={error() ?? (users.error ? message(users.error) : null)} />
            <Link href="/web/admin/users/new" data-nav aria-label={t('admin.users.newUser')} class="btn icon mb-6">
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
                        title={t('admin.users.confirmTitle')}
                        text={t('admin.users.deleteText', { name: String(user().Name) })}
                        action={t('common.delete')}
                        onConfirm={() => remove(user())}
                        onClose={() => setDoomed(null)}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
