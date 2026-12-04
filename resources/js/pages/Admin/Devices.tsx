import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import Confirm from '../../components/Admin/A/Confirm';
import { Notice, message, relative } from '../../components/Admin/A/shared';
import type { Paged } from '../../components/Admin/A/shared';

type Device = {
    Id: string;
    Name: string;
    CustomName?: string | null;
    AppName: string;
    AppVersion: string;
    LastUserName: string;
    DateLastActivity?: string | null;
};

/** The DeviceId this web client sends (see api.ts): its own device is never deleted by « Tout supprimer ». */
const CURRENT = 'larafin-web';

export default function Devices() {
    const [devices, { refetch }] = createResource(() => api<Paged<Device>>('/Devices'));
    const [renaming, setRenaming] = createSignal<{ id: string; value: string } | null>(null);
    const [removing, setRemoving] = createSignal<{ ids: string[]; name: string } | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const others = () => (devices()?.Items ?? []).filter((d) => d.Id !== CURRENT);

    const save = (id: string, name: string) =>
        api('/Devices/Options', { method: 'POST', query: { id }, body: { CustomName: name } }).then(
            () => {
                setRenaming(null);
                void refetch();
            },
            (e) => setError(message(e)),
        );

    const drop = (ids: string[]) =>
        Promise.all(ids.map((id) => api('/Devices', { method: 'DELETE', query: { id } })))
            .catch((e) => setError(message(e)))
            .finally(() => void refetch());

    return (
        <AdminLayout section="devices" title="Appareils">
            <div class="mb-4 flex justify-end">
                <button
                    type="button"
                    class="focusable rounded-full bg-red-600 px-4 py-2 text-sm font-medium text-white disabled:opacity-40"
                    data-nav
                    disabled={others().length === 0}
                    onClick={() => setRemoving({ ids: others().map((d) => d.Id), name: 'tous les appareils' })}
                >
                    Tout supprimer
                </button>
            </div>
            <Notice text={devices.error && message(devices.error)} />
            <Notice text={error()} />
            <ul class="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
                <For each={devices()?.Items}>
                    {(d) => (
                        <li class="flex flex-col space-y-2 rounded-lg bg-raised p-4">
                            <p class="font-medium">{d.CustomName || d.Name}</p>
                            <p class="text-sm text-muted">
                                {d.AppName} {d.AppVersion}
                            </p>
                            <p class="text-sm">{d.LastUserName}</p>
                            <Show when={d.DateLastActivity}>
                                {(t) => <time class="text-sm text-muted">Dernière activité {relative(t())}</time>}
                            </Show>
                            <Show
                                when={renaming()?.id === d.Id}
                                fallback={
                                    <div class="mt-auto flex space-x-2 pt-2">
                                        <button
                                            type="button"
                                            class="focusable rounded-full bg-white/5 px-4 py-1.5 text-sm"
                                            data-nav
                                            onClick={() => setRenaming({ id: d.Id, value: d.CustomName || d.Name })}
                                        >
                                            Renommer
                                        </button>
                                        <Show when={d.Id !== CURRENT}>
                                            <button
                                                type="button"
                                                class="focusable rounded-full bg-white/5 px-4 py-1.5 text-sm"
                                                data-nav
                                                onClick={() => setRemoving({ ids: [d.Id], name: d.CustomName || d.Name })}
                                            >
                                                Supprimer
                                            </button>
                                        </Show>
                                    </div>
                                }
                            >
                                <form
                                    class="mt-auto flex flex-wrap -ml-2 -mb-2 *:ml-2 *:mb-2 pt-2"
                                    onSubmit={(e) => {
                                        e.preventDefault();
                                        void save(d.Id, renaming()?.value.trim() ?? '');
                                    }}
                                >
                                    <label class="sr-only mb-2" for={`device-${d.Id}`}>
                                        Nom de l'appareil
                                    </label>
                                    <input
                                        id={`device-${d.Id}`}
                                        class="mb-2 min-w-0 flex-1 rounded-lg bg-panel px-3 py-2"
                                        value={renaming()?.value ?? ''}
                                        onInput={(e) => setRenaming({ id: d.Id, value: e.currentTarget.value })}
                                    />
                                    <button type="submit" class="focusable mb-2 rounded-full bg-accent px-4 py-1.5 text-sm font-medium text-white" data-nav>
                                        Enregistrer
                                    </button>
                                    <button type="button" class="focusable rounded-full bg-white/5 px-4 py-1.5 text-sm" data-nav onClick={() => setRenaming(null)}>
                                        Annuler
                                    </button>
                                </form>
                            </Show>
                        </li>
                    )}
                </For>
            </ul>

            <Show when={removing()}>
                {(r) => (
                    <Confirm
                        title={`Supprimer ${r().name} ?`}
                        text="Les appareils seront déconnectés. Ton appareil actuel est conservé."
                        action="Supprimer"
                        onClose={() => setRemoving(null)}
                        onConfirm={() => {
                            void drop(r().ids);
                            setRemoving(null);
                        }}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
