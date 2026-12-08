import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_activity } from '../../api/apis/Dashboard';
import { Maintenance_restart, Maintenance_shutdown } from '../../api/apis/Maintenance';
import { System_info, System_refreshLibraries } from '../../api/apis/System';
import { Tasks_index } from '../../api/apis/Tasks';
import type { Info } from '../../api/types.gen';
import AdminLayout from '../../components/templates/AdminLayout';
import Confirm from '../../components/molecules/Confirm';
import Sessions from '../../components/organisms/Admin/Sessions';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import { SEVERITY_ICON, relative } from '../../components/organisms/Admin/shared';
import Storage from '../../components/organisms/Admin/Storage';
import Icon from '../../components/atoms/Icon';

const PATHS: [keyof Info, string][] = [
    ['WebPath', 'admin.dashboard.webPath'],
    ['ProgramDataPath', 'admin.dashboard.programDataPath'],
    ['CachePath', 'admin.dashboard.cachePath'],
    ['InternalMetadataPath', 'admin.dashboard.internalMetadataPath'],
    ['LogPath', 'admin.dashboard.logPath'],
    ['TranscodingTempPath', 'admin.dashboard.transcodingPath'],
];
type Pending = { call: () => Promise<unknown>; title: string; text: string; action: string; done: string };

export default function Dashboard() {
    const [info] = createResource(() => System_info());
    const [activity] = createResource(() => Dashboard_activity({ query: { limit: 7 } }));
    const [tasks] = createResource(() => Tasks_index());
    const [pending, setPending] = createSignal<Pending | null>(null);
    const [notice, setNotice] = createSignal<string | null>(null);
    const [error, setError] = createSignal<string | null>(null);

    const run = (call: Promise<unknown>, done: string) => {
        setError(null);
        setNotice(null);
        return call.then(
            () => setNotice(done),
            (e) => setError(message(e)),
        );
    };

    return (
        <AdminLayout section="dashboard" title={t('admin.dashboard.title')}>
            <div class="grid gap-6 lg:grid-cols-2">
                <section class="surface p-4">
                    <h2 class="section-title">{t('admin.dashboard.server')}</h2>
                    <Alert text={info.error && message(info.error)} />
                    <Show when={info()}>
                        {(i) => (
                            <dl class="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
                                <dt class="text-muted">{t('admin.dashboard.serverName')}</dt>
                                <dd>{i().ServerName}</dd>
                                <dt class="text-muted">{t('admin.dashboard.version')}</dt>
                                <dd>{i().Version}</dd>
                                <dt class="text-muted">{t('admin.dashboard.address')}</dt>
                                <dd>{i().LocalAddress}</dd>
                                <For each={PATHS}>
                                    {([key, label]) => (
                                        <Show when={i()[key]}>
                                            <dt class="text-muted">{t(label)}</dt>
                                            <dd class="break-all">{String(i()[key])}</dd>
                                        </Show>
                                    )}
                                </For>
                            </dl>
                        )}
                    </Show>
                    <div class="mt-4 wrap">
                        <button type="button" class="primary mb-2" data-nav onClick={() => void run(System_refreshLibraries(), t('admin.dashboard.scanDone'))}>
                            <Icon name="refresh" size={18} class="mr-2" />
                            {t('admin.dashboard.scanLibraries')}
                        </button>
                        <button
                            type="button"
                            class="danger mb-2"
                            data-nav
                            onClick={() =>
                                setPending({
                                    call: Maintenance_restart,
                                    title: t('admin.dashboard.restartTitle'),
                                    text: t('admin.dashboard.restartText'),
                                    action: t('admin.dashboard.restart'),
                                    done: t('admin.dashboard.restartDone'),
                                })
                            }
                        >
                            <Icon name="restart_alt" size={18} class="mr-2" />
                            {t('admin.dashboard.restart')}
                        </button>
                        <button
                            type="button"
                            class="danger mb-2"
                            data-nav
                            onClick={() =>
                                setPending({
                                    call: Maintenance_shutdown,
                                    title: t('admin.dashboard.shutdownTitle'),
                                    text: t('admin.dashboard.shutdownText'),
                                    action: t('admin.dashboard.shutdown'),
                                    done: t('admin.dashboard.shutdownDone'),
                                })
                            }
                        >
                            <Icon name="power_settings_new" size={18} class="mr-2" />
                            {t('admin.dashboard.shutdown')}
                        </button>
                    </div>
                    <Show when={notice()}>
                        <p class="mt-4 text-sm text-soft">{notice()}</p>
                    </Show>
                    <Alert text={error()} />
                </section>

                {(info()?.HasPendingRestart || info()?.HasUpdateAvailable) && (
                    <section class="surface p-4 lg:col-span-2">
                        <h2 class="section-title">{t('admin.dashboard.alerts')}</h2>
                        <ul class="grid gap-2 text-sm">
                            {info()?.HasPendingRestart && (
                                <li class="flex items-center space-x-2"><Icon name="warning" class="text-accent" /><span>{t('admin.dashboard.restartNeeded')}</span></li>
                            )}
                            {info()?.HasUpdateAvailable && (
                                <li class="flex items-center space-x-2"><Icon name="system_update" class="text-accent" /><span>{t('admin.dashboard.updateAvailable')}</span></li>
                            )}
                        </ul>
                    </section>
                )}

                <section class="surface p-4">
                    <h2 class="section-title">{t('admin.dashboard.recentActivity')}</h2>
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
                    <h2 class="section-title">{t('admin.dashboard.runningTasks')}</h2>
                    <Alert text={tasks.error && message(tasks.error)} />
                    <ul class="grid gap-2 text-sm">
                        <For each={tasks()?.filter((t) => t.State === 'Running')} fallback={<li class="text-muted">{t('admin.dashboard.noRunningTask')}</li>}>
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
                            void run(p().call(), p().done);
                        }}
                    />
                )}
            </Show>
        </AdminLayout>
    );
}
