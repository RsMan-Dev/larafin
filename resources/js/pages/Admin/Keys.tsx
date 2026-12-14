import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_apiKeyDestroy, Dashboard_apiKeyStore, Dashboard_apiKeys } from '../../api/apis/Dashboard';
import type { ApiKey } from '../../api/types.gen';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import Toast, { flash } from '../../components/atoms/Toast';
import Icon from '../../components/atoms/Icon';

/** Shows only the last four characters of a key. */
const mask = (token: string) => '•'.repeat(Math.max(0, token.length - 4)) + token.slice(-4);

export default function Keys() {
    const [keys, { refetch }] = createResource(() => Dashboard_apiKeys().then((r) => r.Items));
    const [adding, setAdding] = createSignal(false);
    const [appName, setAppName] = createSignal('');
    const [doomed, setDoomed] = createSignal<ApiKey | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [toast, setToast] = createSignal<string | null>(null);

    const create = async (e: SubmitEvent) => {
        e.preventDefault();
        setError(null);
        try {
            await Dashboard_apiKeyStore({ query: { app: appName().trim() } });
            setAdding(false);
            setAppName('');
            flash(setToast, t('common.saved'));
            refetch();
        } catch (err) {
            setError(message(err));
        }
    };

    const revoke = async (key: ApiKey) => {
        setDoomed(null);
        try {
            await Dashboard_apiKeyDestroy({ path: { key: key.AccessToken ?? '' } });
            refetch();
        } catch (err) {
            setError(message(err));
        }
    };

    return (
        <AdminLayout section="keys" title={t('admin.keys.title')}>
            <Alert text={error() ?? (keys.error ? message(keys.error) : null)} />
            <div class="mb-6 flex items-center space-x-4">
                <button
                    type="button"
                    data-nav
                    aria-label={t('admin.keys.newKey')}
                    aria-expanded={adding()}
                    class="icon"
                    onClick={() => setAdding(!adding())}
                >
                    <Icon name="add" />
                </button>
                {adding() && (
                    <form onSubmit={create} class="flex flex-wrap items-end -ml-3 -mb-3 *:ml-3 *:mb-3">
                        <label class="form-field">
                            {t('admin.keys.appName')}
                            <input value={appName()} data-nav onInput={(e) => setAppName(e.currentTarget.value)} />
                        </label>
                        <button type="submit" data-nav class="primary">
                            {t('admin.keys.create')}
                        </button>
                    </form>
                )}
            </div>
            <div class="surface overflow-x-auto">
                <table class="w-full text-left text-sm">
                    <thead class="text-muted">
                        <tr>
                            <th class="px-4 py-3 font-medium">{t('admin.keys.key')}</th>
                            <th class="px-4 py-3 font-medium">{t('admin.keys.app')}</th>
                            <th class="px-4 py-3 font-medium">{t('admin.keys.published')}</th>
                            <th class="px-4 py-3" />
                        </tr>
                    </thead>
                    <tbody>
                        <For each={keys()}>
                            {(key) => (
                                <tr class="border-t border-line">
                                    <td class="px-4 py-3 font-mono">{mask(key.AccessToken ?? '')}</td>
                                    <td class="px-4 py-3">{key.AppName}</td>
                                    <td class="px-4 py-3">{key.DateCreated.slice(0, 10)}</td>
                                    <td class="px-4 py-3 text-right">
                                        <button
                                            type="button"
                                            data-nav
                                            aria-label={t('admin.keys.revokeAria', { app: String(key.AppName) })}
                                            class="icon text-red-400"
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
                {keys()?.length === 0 && <p class="px-4 py-6 text-muted">{t('admin.keys.none')}</p>}
            </div>
            <Show when={doomed()}>
                {(key) => (
                    <Confirm
                        title={t('admin.keys.confirmTitle')}
                        text={t('admin.keys.revokeText', { app: String(key().AppName) })}
                        action={t('admin.keys.revoke')}
                        onConfirm={() => revoke(key())}
                        onClose={() => setDoomed(null)}
                    />
                )}
            </Show>
            <Toast text={toast()} />
        </AdminLayout>
    );
}
