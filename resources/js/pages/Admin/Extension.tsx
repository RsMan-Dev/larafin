import { createResource, For, Show } from 'solid-js';
import { t } from '../../lib/i18n';
import { call, fields, listExtensions, manifestText } from '../../lib/extensionsAdmin';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm from '../../components/organisms/Admin/ConfigForm';
import Alert from '../../components/atoms/Alert';

/** One extension's page: its settings form and its tasks. */
export default function Extension(props: { id: string }) {
    const [ext, { refetch }] = createResource(() => listExtensions().then((all) => all.find((e) => e.id === props.id) ?? null));
    const title = () => (ext() ? manifestText(ext()!, 'manifest.name', ext()!.name) : '') || t('admin.extensions.title');
    return (
        <AdminLayout section="extensions" title={title()}>
            <Alert text={ext.error ? String(ext.error) : ext() === null ? t('admin.extensions.missing') : (ext()?.error ?? '')} />
            <Show when={ext()}>
                {(e) => (
                    <>
                        <Show when={e().description}>
                            <p class="mb-4 text-soft">{manifestText(e(), 'manifest.description', e().description)}</p>
                        </Show>
                        <Show when={e().settings.length}>
                            <ConfigForm value={e().values} fields={fields(e())} save={(values, clear) => call(`/extensions/${e().id}`, { values, clear })} onSaved={() => void refetch()} />
                        </Show>
                        <Show when={e().enabled && e().tasks.length}>
                            <h2 class="mt-8 mb-2 text-xl">{t('admin.extensions.tasks')}</h2>
                            <For each={e().tasks}>
                                {(task) => (
                                    <button type="button" class="btn mr-2 mb-2" data-nav onClick={() => void call(`/extensions/${e().id}/tasks/${task.name}`, {})}>
                                        {manifestText(e(), `manifest.tasks.${task.name}`, task.title || task.name)}
                                    </button>
                                )}
                            </For>
                        </Show>
                    </>
                )}
            </Show>
        </AdminLayout>
    );
}
