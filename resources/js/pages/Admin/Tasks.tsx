import { For, Show, createEffect, createResource, createSignal, onCleanup } from 'solid-js';
import { t } from '../../lib/i18n';
import { Tasks_index, Tasks_run, Tasks_stop, Tasks_triggers } from '../../api/apis/Tasks';
import type { ScheduledTask } from '../../api/types.gen';
import AdminLayout from '../../components/templates/AdminLayout';
import Icon from '../../components/atoms/Icon';
import Alert from '../../components/atoms/Alert';
import Dialog from '../../components/molecules/Dialog';
import TriggerForm, { triggerLabel } from '../../components/organisms/Admin/TriggerForm';
import { loaded } from '../../components/organisms/Admin/ConfigForm';

/** Scheduled tasks grouped by category; running tasks refresh every 3 s, a click opens their triggers. */
export default function Tasks() {
    const [tasks, { refetch }] = createResource(() => Tasks_index());
    const [openId, setOpenId] = createSignal<string>();
    const [error, setError] = createSignal('');
    const list = () => loaded(tasks) ?? [];

    createEffect(() => {
        if (!list().some((t) => t.State === 'Running')) return;
        const timer = setInterval(refetch, 3000);
        onCleanup(() => clearInterval(timer));
    });

    const act = (call: Promise<unknown>) =>
        call.then(
            () => {
                setError('');
                refetch();
            },
            (e) => setError(t('admin.tasks.error', { error: String(e) })),
        );
    const groups = () => {
        const map = new Map<string, ScheduledTask[]>();
        for (const t of list()) map.set(t.Category, [...(map.get(t.Category) ?? []), t]);
        return [...map];
    };

    return (
        <AdminLayout section="tasks" title={t('admin.tasks.title')}>
            <Alert text={error() || (tasks.error && t('admin.tasks.error', { error: String(tasks.error) }))} />
            <div class="grid gap-8">
                <For each={groups()}>
                    {([category, items]) => (
                        <section class="grid gap-3">
                            <h2 class="section-title">{category}</h2>
                            <ul class="surface grid divide-y divide-line">
                                <For each={items}>
                                    {(task) => (
                                        <li class="flex items-center space-x-4 px-4 py-3">
                                            <button type="button" class="bare focusable min-w-0 flex-1 text-left" data-nav onClick={() => setOpenId(task.Id)}>
                                                <span class="block truncate">{task.Name}</span>
                                                <span class="block truncate text-sm text-muted">{task.Description}</span>
                                            </button>
                                            {task.State === 'Running' && <span class="text-sm text-accent">{t('admin.tasks.running')}</span>}
                                            <button
                                                type="button"
                                                class="icon"
                                                data-nav
                                                aria-label={task.State === 'Running' ? t('admin.tasks.stopAria', { name: String(task.Name) }) : t('admin.tasks.startAria', { name: String(task.Name) })}
                                                onClick={() =>
                                                    act(task.State === 'Running' ? Tasks_stop({ path: { taskId: task.Id } }) : Tasks_run({ path: { taskId: task.Id } }))
                                                }
                                            >
                                                <Icon name={task.State === 'Running' ? 'stop' : 'play_arrow'} />
                                            </button>
                                        </li>
                                    )}
                                </For>
                            </ul>
                        </section>
                    )}
                </For>
            </div>
            <Show when={list().find((t) => t.Id === openId())}>
                {(task) => (
                    <Dialog title={task().Name} onClose={() => setOpenId()} footer={<button type="button" data-nav onClick={() => setOpenId()}>{t('common.close')}</button>}>
                        {task().Triggers.length > 0 ? (
                            <ul class="grid gap-2">
                                <For each={task().Triggers}>
                                    {(trigger, i) => (
                                        <li class="flex items-center justify-between space-x-2 text-sm">
                                            <span>{triggerLabel(trigger)}</span>
                                            <Show when={!task().Key.startsWith('extension:')}>
                                                <button
                                                    type="button"
                                                    class="icon"
                                                    data-nav
                                                    aria-label={t('admin.tasks.removeTrigger')}
                                                    onClick={() =>
                                                        act(Tasks_triggers({ path: { taskId: task().Id }, body: task().Triggers.filter((_, j) => j !== i()) }))
                                                    }
                                                >
                                                    <Icon name="delete" />
                                                </button>
                                            </Show>
                                        </li>
                                    )}
                                </For>
                            </ul>
                        ) : (
                            <p class="text-muted">{t('admin.tasks.noTrigger')}</p>
                        )}
                        <Show when={!task().Key.startsWith('extension:')}>
                            <TriggerForm add={(t) => act(Tasks_triggers({ path: { taskId: task().Id }, body: [...task().Triggers, t] }))} />
                        </Show>
                    </Dialog>
                )}
            </Show>
        </AdminLayout>
    );
}
