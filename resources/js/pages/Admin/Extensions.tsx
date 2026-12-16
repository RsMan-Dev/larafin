import { createResource, For, Show } from 'solid-js';
import { Link } from '../../lib/inertia';
import { t } from '../../lib/i18n';
import { call, configurable, extensionsChanged, listExtensions, manifestText } from '../../lib/extensionsAdmin';
import AdminLayout from '../../components/templates/AdminLayout';
import Alert from '../../components/atoms/Alert';
import Icon from '../../components/atoms/Icon';

/** Extensions: one line each, its switch, and once enabled a button to its own settings page. */
export default function Extensions() {
    const [list, { refetch }] = createResource(listExtensions);
    return (
        <AdminLayout section="extensions" title={t('admin.extensions.title')}>
            <Alert text={list.error ? String(list.error) : ''} />
            <Show when={!list.error && list()?.length === 0}>
                <p class="text-muted">{t('admin.extensions.none')}</p>
            </Show>
            <ul class="flex flex-col space-y-2">
                <For each={list.error ? [] : list()}>
                    {(e) => (
                        <li class="surface flex items-center rounded-xl p-4">
                            <div class="min-w-0 flex-1">
                                <div class="flex items-baseline">
                                    <span class="truncate font-medium">{manifestText(e, 'manifest.name', e.name || e.id)}</span>
                                    <span class="ml-2 text-sm text-muted">{e.version}</span>
                                    <Show when={e.builtin}>
                                        <span class="ml-2 rounded bg-white/10 px-2 text-xs text-soft">{t('admin.extensions.builtin')}</span>
                                    </Show>
                                </div>
                                <Show when={e.description}>
                                    <p class="line-clamp-2 text-sm text-soft">{manifestText(e, 'manifest.description', e.description)}</p>
                                </Show>
                                <Alert text={e.error ?? ''} />
                            </div>
                            <label class="check ml-4 shrink-0">
                                <input
                                    type="checkbox"
                                    checked={e.enabled}
                                    disabled={!!e.error}
                                    data-nav
                                    onChange={(ev) => void call(`/extensions/${e.id}`, { enabled: ev.currentTarget.checked }).then(refetch).then(extensionsChanged)}
                                />
                                <span>{e.enabled ? t('admin.extensions.enabled') : t('admin.extensions.disabled')}</span>
                            </label>
                            <Show when={configurable(e)}>
                                <Link href={`/web/admin/extensions/${e.id}`} class="btn ml-4 shrink-0" data-nav>
                                    <Icon name="settings" class="mr-2" />
                                    {t('admin.extensions.settings')}
                                </Link>
                            </Show>
                        </li>
                    )}
                </For>
            </ul>
        </AdminLayout>
    );
}
