import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_deviceDestroy, Dashboard_deviceIndex, Dashboard_deviceOptionsUpdate } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import { relative } from '../../components/organisms/Admin/shared';

/** The DeviceId this web client sends (see api.ts): its own device is never deleted by « Tout supprimer ». */
const CURRENT = 'larafin-web';

export default function Devices() {
    const [devices, { refetch }] = createResource(() => Dashboard_deviceIndex());
    const [renaming, setRenaming] = createSignal<{ id: string; value: string } | null>(null);
    const [removing, setRemoving] = createSignal<{ ids: string[]; name: string } | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const others = () => (devices()?.Items ?? []).filter((d) => d.Id !== CURRENT);

    const save = (id: string, name: string) =>
        Dashboard_deviceOptionsUpdate({ query: { id }, body: { CustomName: name } }).then(
            () => {
                setRenaming(null);
                void refetch();
            },
            (e) => setError(message(e)),
        );

    return (
        <AdminLayout section="devices" title={t('admin.devices.title')}>
            <div class="mb-4 flex justify-end">
                <button
                    type="button"
                    class="danger"
                    data-nav
                    disabled={others().length === 0}
                    onClick={() => setRemoving({ ids: others().map((d) => d.Id), name: t('admin.devices.allDevices') })}
                >
                    {t('admin.devices.removeAll')}
                </button>
            </div>
            <Alert text={devices.error && message(devices.error)} />
            <Alert text={error()} />
            <ul class="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
                <For each={devices()?.Items}>
                    {(d) => (
                        <li class="stack surface p-4">
                            <p class="font-medium">{d.CustomName || d.Name}</p>
                            <p class="text-sm text-muted">
                                {d.AppName} {d.AppVersion}
                            </p>
                            <p class="text-sm">{d.LastUserName}</p>
                            <Show when={d.DateLastActivity}>
                                {(last) => <time class="text-sm text-muted">{t('admin.devices.lastActivity', { when: relative(last()) })}</time>}
                            </Show>
                            {renaming()?.id === d.Id ? (
                                <form
                                    class="mt-auto wrap pt-2"
                                    onSubmit={(e) => {
                                        e.preventDefault();
                                        void save(d.Id, renaming()?.value.trim() ?? '');
                                    }}
                                >
                                    <label class="sr-only mb-2" for={`device-${d.Id}`}>
                                        {t('admin.devices.nameLabel')}
                                    </label>
                                    <input
                                        id={`device-${d.Id}`}
                                        class="mb-2 min-w-0 flex-1"
                                        value={renaming()?.value ?? ''}
                                        onInput={(e) => setRenaming({ id: d.Id, value: e.currentTarget.value })}
                                    />
                                    <button type="submit" class="primary mb-2" data-nav>
                                        {t('common.save')}
                                    </button>
                                    <button type="button" data-nav onClick={() => setRenaming(null)}>
                                        {t('common.cancel')}
                                    </button>
                                </form>
                            ) : (
                                <div class="mt-auto flex space-x-2 pt-2">
                                    <button
                                        type="button"
                                        data-nav
                                        onClick={() => setRenaming({ id: d.Id, value: d.CustomName || d.Name })}
                                    >
                                        {t('admin.devices.rename')}
                                    </button>
                                    {d.Id !== CURRENT && (
                                        <button
                                            type="button"
                                            data-nav
                                            onClick={() => setRemoving({ ids: [d.Id], name: d.CustomName || d.Name })}
                                        >
                                            {t('common.delete')}
                                        </button>
                                    )}
                                </div>
                            )}
                        </li>
                    )}
                </For>
            </ul>

            <Show when={removing()}>
                {(r) => (
                    <Confirm
                        title={t('admin.devices.deleteTitle', { name: String(r().name) })}
                        text={t('admin.devices.deleteText')}
                        action={t('common.delete')}
                        onClose={() => setRemoving(null)}
                        onConfirm={() => {
                            void Promise.all(r().ids.map((id) => Dashboard_deviceDestroy({ query: { id } })))
                                .catch((e) => setError(message(e)))
                                .finally(() => void refetch());
                            setRemoving(null);
                        }}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
