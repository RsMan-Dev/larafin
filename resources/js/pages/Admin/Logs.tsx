import { For, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Maintenance_index, Maintenance_show } from '../../api/apis/Maintenance';
import AdminLayout from '../../components/templates/AdminLayout';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import { relative } from '../../components/organisms/Admin/shared';

const size = (bytes: number) =>
    bytes >= 1048576 ? t('admin.logs.megabytes', { size: (bytes / 1048576).toFixed(1) }) : t('admin.logs.kilobytes', { size: Math.ceil(bytes / 1024) });

export default function Logs() {
    const [logs] = createResource(() => Maintenance_index());
    const [name, setName] = createSignal<string | null>(null);
    const [text] = createResource(name, (file) => Maintenance_show({ query: { name: file } }));

    return (
        <AdminLayout section="logs" title={t('admin.logs.title')}>
            <div class="grid gap-6 lg:grid-cols-[minmax(0,1fr)_2fr]">
                <div class="min-w-0">
                    <Alert text={logs.error && message(logs.error)} />
                    <ul class="grid gap-1">
                        <For each={logs()}>
                            {(f) => (
                                <li>
                                    <button
                                        type="button"
                                        class="nav-link flex w-full items-center justify-between space-x-4 text-left"
                                        data-nav
                                        aria-pressed={name() === f.Name}
                                        onClick={() => setName(f.Name)}
                                    >
                                        <span class="truncate">{f.Name}</span>
                                        <span class="shrink-0 text-muted">
                                            {f.DateModified ? relative(f.DateModified) : ''} · {size(f.Size)}
                                        </span>
                                    </button>
                                </li>
                            )}
                        </For>
                    </ul>
                </div>
                <div class="min-w-0">
                    <Alert text={text.error && message(text.error)} />
                    <pre
                        class="focusable max-h-[70vh] overflow-auto surface p-4 font-mono text-xs whitespace-pre text-soft"
                        tabIndex={0}
                    >
                        {text() ?? (name() ? t('common.loading') : t('admin.logs.pick'))}
                    </pre>
                </div>
            </div>
        </AdminLayout>
    );
}
