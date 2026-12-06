import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import Confirm from '../../components/Confirm';
import { Input } from '../../components/Admin/B/Field';
import { Banner, Toast, flash, message } from '../../components/Admin/B/Notice';
import type { Paged } from '../../components/Admin/B/types';
import Icon from '../../components/Icon';

type ApiKey = { AccessToken: string; AppName: string; DateCreated: string };

/** Shows only the last four characters of a key. */
const mask = (token: string) => '•'.repeat(Math.max(0, token.length - 4)) + token.slice(-4);

export default function Keys() {
    const [keys, { refetch }] = createResource(() => api<Paged<ApiKey>>('/Auth/Keys').then((r) => r.Items));
    const [adding, setAdding] = createSignal(false);
    const [appName, setAppName] = createSignal('');
    const [doomed, setDoomed] = createSignal<ApiKey | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [toast, setToast] = createSignal<string | null>(null);

    const create = async (e: SubmitEvent) => {
        e.preventDefault();
        setError(null);
        try {
            await api('/Auth/Keys', { method: 'POST', query: { app: appName().trim() } });
            setAdding(false);
            setAppName('');
            flash(setToast, 'Enregistré');
            refetch();
        } catch (err) {
            setError(message(err));
        }
    };

    const revoke = async (key: ApiKey) => {
        setDoomed(null);
        try {
            await api(`/Auth/Keys/${key.AccessToken}`, { method: 'DELETE' });
            refetch();
        } catch (err) {
            setError(message(err));
        }
    };

    return (
        <AdminLayout section="keys" title="Clés d'API">
            <Banner error={error() ?? (keys.error ? message(keys.error) : null)} />
            <div class="mb-6 flex items-center space-x-4">
                <button
                    type="button"
                    data-nav
                    aria-label="Nouvelle clé d'API"
                    aria-expanded={adding()}
                    class="focusable grid h-10 w-10 place-items-center rounded-full bg-raised"
                    onClick={() => setAdding(!adding())}
                >
                    <Icon name="add" />
                </button>
                <Show when={adding()}>
                    <form onSubmit={create} class="flex flex-wrap items-end -ml-3 -mb-3 *:ml-3 *:mb-3">
                        <Input label="Nom de l'application" value={appName()} onInput={(v) => setAppName(v)} />
                        <button type="submit" data-nav class="focusable rounded-full bg-accent px-5 py-2 font-medium text-accent-on">
                            Créer
                        </button>
                    </form>
                </Show>
            </div>
            <div class="overflow-x-auto rounded-lg bg-raised">
                <table class="w-full text-left text-sm">
                    <thead class="text-muted">
                        <tr>
                            <th class="px-4 py-3 font-medium">Clé API</th>
                            <th class="px-4 py-3 font-medium">Application</th>
                            <th class="px-4 py-3 font-medium">Date de publication</th>
                            <th class="px-4 py-3" />
                        </tr>
                    </thead>
                    <tbody>
                        <For each={keys()}>
                            {(key) => (
                                <tr class="border-t border-line">
                                    <td class="px-4 py-3 font-mono">{mask(key.AccessToken)}</td>
                                    <td class="px-4 py-3">{key.AppName}</td>
                                    <td class="px-4 py-3">{key.DateCreated.slice(0, 10)}</td>
                                    <td class="px-4 py-3 text-right">
                                        <button
                                            type="button"
                                            data-nav
                                            aria-label={`Révoquer ${key.AppName}`}
                                            class="focusable grid h-9 w-9 place-items-center rounded-full text-red-400 hover:bg-white/10"
                                            onClick={() => setDoomed(key)}
                                        >
                                            <Icon name="delete" />
                                        </button>
                                    </td>
                                </tr>
                            )}
                        </For>
                    </tbody>
                </table>
                <Show when={keys()?.length === 0}>
                    <p class="px-4 py-6 text-muted">Aucune clé d'API</p>
                </Show>
            </div>
            <Show when={doomed()}>
                {(key) => (
                    <Confirm
                        title="Confirmation"
                        text={`Révoquer la clé de ${key().AppName} ?`}
                        action="Révoquer"
                        onConfirm={() => revoke(key())}
                        onClose={() => setDoomed(null)}
                    />
                )}
            </Show>
            <Toast text={toast()} />
        </AdminLayout>
    );
}
