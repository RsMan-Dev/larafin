import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import Confirm from '../../components/Admin/A/Confirm';
import Sessions from '../../components/Admin/A/Sessions';
import { Notice, SEVERITY_ICON, message, relative } from '../../components/Admin/A/shared';
import type { ActivityEntry, Paged } from '../../components/Admin/A/shared';
import Icon from '../../components/Icon';

type Info = {
    ServerName: string;
    Version: string;
    OperatingSystemDisplayName: string;
    LocalAddress: string;
};
type Task = { Id: string; Name: string; State: string };
type Pending = { path: string; title: string; text: string; action: string; done: string };

const button = 'focusable flex items-center gap-2 rounded-full px-4 py-2 text-sm font-medium';

export default function Dashboard() {
    const [info] = createResource(() => api<Info>('/System/Info'));
    const [activity] = createResource(() => api<Paged<ActivityEntry>>('/System/ActivityLog/Entries', { query: { limit: 7 } }));
    const [tasks] = createResource(() => api<Task[]>('/ScheduledTasks'));
    const [pending, setPending] = createSignal<Pending | null>(null);
    const [notice, setNotice] = createSignal<string | null>(null);
    const [error, setError] = createSignal<string | null>(null);

    const run = (path: string, done: string) => {
        setError(null);
        setNotice(null);
        return api(path, { method: 'POST' }).then(
            () => setNotice(done),
            (e) => setError(message(e)),
        );
    };

    return (
        <AdminLayout section="dashboard" title="Tableau de bord">
            <div class="grid gap-6 lg:grid-cols-2">
                <section class="rounded-lg bg-raised p-4">
                    <h2 class="mb-4 text-lg font-semibold">Serveur</h2>
                    <Notice text={info.error && message(info.error)} />
                    <Show when={info()}>
                        {(i) => (
                            <dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
                                <dt class="text-muted">Nom du serveur</dt>
                                <dd>{i().ServerName}</dd>
                                <dt class="text-muted">Version</dt>
                                <dd>{i().Version}</dd>
                                <dt class="text-muted">Système</dt>
                                <dd>{i().OperatingSystemDisplayName || '—'}</dd>
                                <dt class="text-muted">Adresse</dt>
                                <dd>{i().LocalAddress}</dd>
                            </dl>
                        )}
                    </Show>
                    <div class="mt-4 flex flex-wrap gap-2">
                        <button type="button" class={`${button} bg-accent text-white`} data-nav onClick={() => void run('/Library/Refresh', 'Analyse des bibliothèques lancée')}>
                            <Icon name="refresh" size={18} />
                            Analyser toutes les bibliothèques
                        </button>
                        <button
                            type="button"
                            class={`${button} bg-red-600 text-white`}
                            data-nav
                            onClick={() =>
                                setPending({
                                    path: '/System/Restart',
                                    title: 'Redémarrer le serveur ?',
                                    text: 'Les lecteurs et les appareils connectés seront interrompus.',
                                    action: 'Redémarrer',
                                    done: 'Redémarrage demandé',
                                })
                            }
                        >
                            <Icon name="restart_alt" size={18} />
                            Redémarrer
                        </button>
                        <button
                            type="button"
                            class={`${button} bg-red-600 text-white`}
                            data-nav
                            onClick={() =>
                                setPending({
                                    path: '/System/Shutdown',
                                    title: 'Arrêter le serveur ?',
                                    text: 'Le serveur devra être relancé à la main.',
                                    action: 'Arrêter',
                                    done: 'Arrêt demandé',
                                })
                            }
                        >
                            <Icon name="power_settings_new" size={18} />
                            Arrêter
                        </button>
                    </div>
                    <Show when={notice()}>
                        <p class="mt-4 text-sm text-soft">{notice()}</p>
                    </Show>
                    <Notice text={error()} />
                </section>

                <section class="rounded-lg bg-raised p-4">
                    <h2 class="mb-4 text-lg font-semibold">Activité récente</h2>
                    <Notice text={activity.error && message(activity.error)} />
                    <ul class="grid gap-4">
                        <For each={activity()?.Items}>
                            {(e) => (
                                <li class="flex items-start gap-3">
                                    <Icon name={SEVERITY_ICON[e.Severity] ?? 'notifications'} class="text-accent" />
                                    <div class="min-w-0">
                                        <p>{e.Name}</p>
                                        <time class="text-sm text-muted" datetime={e.Date}>
                                            {relative(e.Date)}
                                        </time>
                                    </div>
                                </li>
                            )}
                        </For>
                    </ul>
                </section>

                <Sessions />

                <section class="rounded-lg bg-raised p-4 lg:col-span-2">
                    <h2 class="mb-4 text-lg font-semibold">Tâches en cours</h2>
                    <Notice text={tasks.error && message(tasks.error)} />
                    <ul class="grid gap-2 text-sm">
                        <For each={tasks()?.filter((t) => t.State === 'Running')} fallback={<li class="text-muted">Aucune tâche en cours</li>}>
                            {(t) => <li>{t.Name}</li>}
                        </For>
                    </ul>
                </section>
            </div>

            <Show when={pending()}>
                {(p) => (
                    <Confirm
                        title={p().title}
                        text={p().text}
                        action={p().action}
                        onClose={() => setPending(null)}
                        onConfirm={() => {
                            setPending(null);
                            void run(p().path, p().done);
                        }}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
