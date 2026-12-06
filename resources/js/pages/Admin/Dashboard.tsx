import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../lib/api';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import Sessions from '../../components/organisms/Admin/Sessions';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import { SEVERITY_ICON, relative } from '../../components/organisms/Admin/shared';
import type { ActivityEntry, Paged } from '../../components/organisms/Admin/shared';
import Storage from '../../components/organisms/Admin/Storage';
import Icon from '../../components/atoms/Icon';

type Info = {
    ServerName: string;
    Version: string;
    LocalAddress: string;
    HasPendingRestart?: boolean;
    HasUpdateAvailable?: boolean;
    WebPath?: string;
    CachePath?: string;
    LogPath?: string;
    InternalMetadataPath?: string;
    ProgramDataPath?: string;
    TranscodingTempPath?: string;
};
const PATHS: [keyof Info, string][] = [
    ['WebPath', 'Dossier web'],
    ['ProgramDataPath', 'Données du programme'],
    ['CachePath', 'Cache'],
    ['InternalMetadataPath', 'Métadonnées'],
    ['LogPath', 'Journaux'],
    ['TranscodingTempPath', 'Transcodage'],
];
type Task = { Id: string; Name: string; State: string };
type Pending = { path: string; title: string; text: string; action: string; done: string };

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
                <section class="surface p-4">
                    <h2 class="section-title">Serveur</h2>
                    <Alert text={info.error && message(info.error)} />
                    <Show when={info()}>
                        {(i) => (
                            <dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
                                <dt class="text-muted">Nom du serveur</dt>
                                <dd>{i().ServerName}</dd>
                                <dt class="text-muted">Version</dt>
                                <dd>{i().Version}</dd>
                                <dt class="text-muted">Adresse</dt>
                                <dd>{i().LocalAddress}</dd>
                                <For each={PATHS}>
                                    {([key, label]) => (
                                        <Show when={i()[key]}>
                                            <dt class="text-muted">{label}</dt>
                                            <dd class="break-all">{String(i()[key])}</dd>
                                        </Show>
                                    )}
                                </For>
                            </dl>
                        )}
                    </Show>
                    <div class="mt-4 wrap">
                        <button type="button" class="primary mb-2" data-nav onClick={() => void run('/Library/Refresh', 'Analyse des bibliothèques lancée')}>
                            <Icon name="refresh" size={18} class="mr-2" />
                            Analyser toutes les bibliothèques
                        </button>
                        <button
                            type="button"
                            class="danger mb-2"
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
                            <Icon name="restart_alt" size={18} class="mr-2" />
                            Redémarrer
                        </button>
                        <button
                            type="button"
                            class="danger mb-2"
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
                            <Icon name="power_settings_new" size={18} class="mr-2" />
                            Arrêter
                        </button>
                    </div>
                    <Show when={notice()}>
                        <p class="mt-4 text-sm text-soft">{notice()}</p>
                    </Show>
                    <Alert text={error()} />
                </section>

                <Show when={info()?.HasPendingRestart || info()?.HasUpdateAvailable}>
                    <section class="surface p-4 lg:col-span-2">
                        <h2 class="section-title">Alertes</h2>
                        <ul class="grid gap-2 text-sm">
                            <Show when={info()?.HasPendingRestart}>
                                <li class="flex items-center space-x-2"><Icon name="warning" class="text-accent" /><span>Un redémarrage du serveur est nécessaire.</span></li>
                            </Show>
                            <Show when={info()?.HasUpdateAvailable}>
                                <li class="flex items-center space-x-2"><Icon name="system_update" class="text-accent" /><span>Une mise à jour du serveur est disponible.</span></li>
                            </Show>
                        </ul>
                    </section>
                </Show>

                <section class="surface p-4">
                    <h2 class="section-title">Activité récente</h2>
                    <Alert text={activity.error && message(activity.error)} />
                    <ul class="grid gap-4">
                        <For each={activity()?.Items}>
                            {(e) => (
                                <li class="flex items-start space-x-3">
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

                <Storage />

                <section class="surface p-4 lg:col-span-2">
                    <h2 class="section-title">Tâches en cours</h2>
                    <Alert text={tasks.error && message(tasks.error)} />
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
