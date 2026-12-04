import { For, Show, createEffect, createResource, createSignal, onCleanup } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import Icon from '../../components/Icon';
import Modal from '../../components/Admin/C/Modal';
import { loaded } from '../../components/Admin/C/ConfigForm';

type Trigger = { Type: string; IntervalTicks?: number; TimeOfDayTicks?: number; [key: string]: unknown };
type Task = { Id: string; Name: string; Description: string; Category: string; State: string; Triggers: Trigger[] };

const HOUR = 36e9; // ticks per hour
const clock = (ticks = 0) => `${Math.floor(ticks / HOUR)}:${String(Math.floor((ticks % HOUR) / 6e8)).padStart(2, '0')}`;
const label = (t: Trigger) =>
    t.Type === 'IntervalTrigger'
        ? `Toutes les ${Math.round((t.IntervalTicks ?? 0) / HOUR)} h`
        : t.Type === 'DailyTrigger'
          ? `Chaque jour à ${clock(t.TimeOfDayTicks)}`
          : t.Type;

/** Scheduled tasks grouped by category; running tasks refresh every 3 s, a click opens their triggers. */
export default function Tasks() {
    const [tasks, { refetch }] = createResource(() => api<Task[]>('/ScheduledTasks'));
    const [openId, setOpenId] = createSignal<string>();
    const [error, setError] = createSignal('');
    const list = () => loaded(tasks) ?? [];
    const running = () => list().some((t) => t.State === 'Running');
    const current = () => list().find((t) => t.Id === openId());

    createEffect(() => {
        if (!running()) return;
        const timer = setInterval(refetch, 3000);
        onCleanup(() => clearInterval(timer));
    });

    const act = (call: Promise<unknown>) =>
        call.then(
            () => {
                setError('');
                refetch();
            },
            (e) => setError(`Erreur : ${e}`),
        );
    const groups = () => {
        const map = new Map<string, Task[]>();
        for (const t of list()) map.set(t.Category, [...(map.get(t.Category) ?? []), t]);
        return [...map];
    };

    return (
        <AdminLayout section="tasks" title="Tâches planifiées">
            <Show when={error() || tasks.error}>
                <p role="alert" class="mb-6 rounded bg-red-950/60 px-3 py-2 text-sm text-red-200">{error() || `Erreur : ${tasks.error}`}</p>
            </Show>
            <div class="grid gap-8">
                <For each={groups()}>
                    {([category, items]) => (
                        <section class="grid gap-3">
                            <h2 class="text-lg font-medium">{category}</h2>
                            <ul class="grid divide-y divide-line rounded-lg bg-raised">
                                <For each={items}>
                                    {(task) => (
                                        <li class="flex items-center space-x-4 px-4 py-3">
                                            <button type="button" class="focusable min-w-0 flex-1 text-left" data-nav onClick={() => setOpenId(task.Id)}>
                                                <span class="block truncate">{task.Name}</span>
                                                <span class="block truncate text-sm text-muted">{task.Description}</span>
                                            </button>
                                            <Show when={task.State === 'Running'}>
                                                <span class="text-sm text-accent">En cours</span>
                                            </Show>
                                            <button
                                                type="button"
                                                class="focusable grid h-10 w-10 shrink-0 place-items-center rounded-full text-soft hover:bg-white/10"
                                                data-nav
                                                aria-label={task.State === 'Running' ? `Arrêter ${task.Name}` : `Lancer ${task.Name}`}
                                                onClick={() =>
                                                    act(
                                                        api(`/ScheduledTasks/Running/${task.Id}`, {
                                                            method: task.State === 'Running' ? 'DELETE' : 'POST',
                                                        }),
                                                    )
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
            <Show when={current()}>
                {(task) => (
                    <Modal title={task().Name} onClose={() => setOpenId()}>
                        <Show when={task().Triggers.length} fallback={<p class="text-muted">Aucun déclencheur.</p>}>
                            <ul class="grid gap-2">
                                <For each={task().Triggers}>
                                    {(t, i) => (
                                        <li class="flex items-center justify-between space-x-2 text-sm">
                                            <span>{label(t)}</span>
                                            <button
                                                type="button"
                                                class="focusable grid h-9 w-9 place-items-center rounded-full text-soft hover:bg-white/10"
                                                data-nav
                                                aria-label="Supprimer le déclencheur"
                                                onClick={() =>
                                                    act(api(`/ScheduledTasks/${task().Id}/Triggers`, {
                                                        method: 'POST',
                                                        body: task().Triggers.filter((_, j) => j !== i()),
                                                    }))
                                                }
                                            >
                                                <Icon name="delete" />
                                            </button>
                                        </li>
                                    )}
                                </For>
                            </ul>
                        </Show>
                    </Modal>
                )}
            </Show>
        </AdminLayout>
    );
}
