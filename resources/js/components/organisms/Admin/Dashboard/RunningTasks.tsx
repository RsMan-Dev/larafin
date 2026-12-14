import { For, Show, createResource } from 'solid-js';
import { createTimer } from '@solid-primitives/timer';
import { Tasks_index } from '../../../../api/apis/Tasks';
import { message } from '../../../../lib/errors';
import { t } from '../../../../lib/i18n';
import Alert from '../../../atoms/Alert';

/** Scheduled tasks running now, with their progress; hidden when none runs. Refreshed every 10 s. */
export default function RunningTasks() {
    const [tasks, { refetch }] = createResource(() => Tasks_index());
    createTimer(() => void refetch(), 10_000, setInterval);
    const running = () => (tasks() ?? []).filter((task) => task.State === 'Running');
    return (
        <Show when={running().length > 0}>
            <section class="dashboard-card">
                <h2 class="section-title">{t('admin.dashboard.runningTasks')}</h2>
                <Alert text={tasks.error && message(tasks.error)} />
                <ul class="grid gap-4">
                    <For each={running()}>
                        {(task) => (
                            <li class="grid gap-1">
                                <p>{task.Name}</p>
                                <div class="h-1 rounded bg-white/10">
                                    <div class="h-1 rounded bg-accent" style={{ width: `${task.CurrentProgressPercentage ?? 0}%` }} />
                                </div>
                            </li>
                        )}
                    </For>
                </ul>
            </section>
        </Show>
    );
}
