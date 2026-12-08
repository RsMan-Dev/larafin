import { createResource, For, Show } from 'solid-js';
import { t } from '../../lib/i18n';
import { authorization } from '../../lib/api';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, type Obj } from '../../components/organisms/Admin/ConfigForm';
import Alert from '../../components/atoms/Alert';

type Setting = { key: string; label: string; kind: string; options: string[] };
type Listed = {
    id: string;
    name: string;
    version: string;
    description: string;
    enabled: boolean;
    error: string | null;
    tasks: { name: string; title: string }[];
    settings: Setting[];
    values: Obj;
};

// The /extensions routes sit outside the generated client: they are not part of Jellyfin's API.
const call = (path: string, body?: object) =>
    fetch(path, {
        method: body ? 'POST' : 'GET',
        headers: { Authorization: authorization(), 'Content-Type': 'application/json' },
        body: body && JSON.stringify(body),
    }).then((r) => {
        if (!r.ok) throw new Error(`${r.status} ${r.statusText}`);
        return r.status === 204 ? undefined : r.json();
    });

const fields = (settings: Setting[]): Field[] =>
    settings.map((s) => ({
        key: s.key,
        label: s.label,
        kind: (['select', 'bool', 'number', 'area'].includes(s.kind) ? s.kind : 'text') as Field['kind'],
        options: s.options.map((o) => [o, o]),
    }));

/** Extensions: each one's state and error, its switch, its settings form and its tasks. */
export default function Extensions() {
    const [list, { refetch }] = createResource(() => call('/extensions') as Promise<Listed[]>);
    return (
        <AdminLayout section="extensions" title={t('admin.extensions.title')}>
            <Alert text={list.error ? String(list.error) : ''} />
            <Show when={!list.error && list()?.length === 0}>
                <p class="text-muted">{t('admin.extensions.none')}</p>
            </Show>
            <For each={list.error ? [] : list()}>
                {(e) => (
                    <section class="mb-8">
                        <h2 class="mb-1 flex items-center text-xl">
                            {e.name || e.id}
                            <span class="ml-2 text-sm text-muted">{e.version}</span>
                        </h2>
                        <Show when={e.description}>
                            <p class="mb-2 text-soft">{e.description}</p>
                        </Show>
                        <Alert text={e.error ?? ''} />
                        <label class="mb-4 flex items-center">
                            <input type="checkbox" checked={e.enabled} disabled={!!e.error} onChange={(ev) => void call(`/extensions/${e.id}`, { enabled: ev.currentTarget.checked }).then(refetch)} />
                            <span class="ml-2">{t('admin.extensions.enabled')}</span>
                        </label>
                        <Show when={e.enabled && e.settings.length}>
                            <ConfigForm value={e.values} fields={fields(e.settings)} save={(values) => call(`/extensions/${e.id}`, { values })} onSaved={() => void refetch()} />
                        </Show>
                        <Show when={e.enabled}>
                            <For each={e.tasks}>
                                {(t) => (
                                    <button type="button" class="mt-2 mr-2" onClick={() => void call(`/extensions/${e.id}/tasks/${t.name}`, {})}>
                                        {t.title || t.name}
                                    </button>
                                )}
                            </For>
                        </Show>
                    </section>
                )}
            </For>
        </AdminLayout>
    );
}
