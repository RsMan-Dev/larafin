import { usePage } from 'inertia-adapter-solid';
import { For, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import { Notice, message, relative } from '../../components/Admin/A/shared';
import type { SharedProps } from '../../types';

type LogFile = { Name: string; Size: number; DateModified?: string | null };

const size = (bytes: number) => (bytes >= 1048576 ? `${(bytes / 1048576).toFixed(1)} Mo` : `${Math.ceil(bytes / 1024)} Ko`);

export default function Logs() {
    const page = usePage<SharedProps>();
    const [logs] = createResource(() => api<LogFile[]>('/System/Logs'));
    const [name, setName] = createSignal<string | null>(null);
    // The log is plain text, so api() (which parses JSON) is not used; the auth header matches api.ts.
    const [text] = createResource(name, async (file) => {
        const token = page.props.api?.token;
        const auth = `MediaBrowser Client="larafin web", Device="Navigateur", DeviceId="larafin-web", Version="1"${token ? `, Token="${token}"` : ''}`;
        const res = await fetch(`/System/Logs/Log?name=${encodeURIComponent(file)}`, { headers: { Authorization: auth } });
        if (!res.ok) throw new Error(`${res.status} /System/Logs/Log`);
        return res.text();
    });

    return (
        <AdminLayout section="logs" title="Journaux">
            <div class="grid gap-6 lg:grid-cols-[minmax(0,1fr)_2fr]">
                <div class="min-w-0">
                    <Notice text={logs.error && message(logs.error)} />
                    <ul class="grid gap-1">
                        <For each={logs()}>
                            {(f) => (
                                <li>
                                    <button
                                        type="button"
                                        class={`focusable flex w-full items-center justify-between space-x-4 rounded-lg px-4 py-2.5 text-left text-sm ${name() === f.Name ? 'bg-white/10 text-white' : 'text-soft'}`}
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
                    <Notice text={text.error && message(text.error)} />
                    <pre
                        class="focusable max-h-[70vh] overflow-auto rounded-lg bg-panel p-4 font-mono text-xs whitespace-pre text-soft"
                        tabIndex={0}
                    >
                        {text() ?? (name() ? 'Chargement…' : 'Choisis un journal dans la liste.')}
                    </pre>
                </div>
            </div>
        </AdminLayout>
    );
}
