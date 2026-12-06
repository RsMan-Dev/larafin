import { For, Show, createSignal } from 'solid-js';

export type Trigger = { Type: string; IntervalTicks?: number; TimeOfDayTicks?: number; DayOfWeek?: string; MaxRuntimeTicks?: number; [key: string]: unknown };

const MINUTE = 6e8; // ticks per minute
const HOUR = 60 * MINUTE;
const DAYS: [string, string][] = [['Sunday', 'Dimanche'], ['Monday', 'Lundi'], ['Tuesday', 'Mardi'], ['Wednesday', 'Mercredi'], ['Thursday', 'Jeudi'], ['Friday', 'Vendredi'], ['Saturday', 'Samedi']];
const INTERVALS = [15, 30, 60, 120, 180, 240, 360, 480, 720, 1440];
const TYPES: [string, string][] = [['DailyTrigger', 'Quotidien'], ['WeeklyTrigger', 'Hebdomadaire'], ['IntervalTrigger', 'Intervalle'], ['StartupTrigger', 'Au démarrage du serveur']];
const field = 'focusable rounded bg-raised px-3 py-2 outline-none';

const clock = (ticks = 0) => `${Math.floor(ticks / HOUR)}:${String(Math.floor((ticks % HOUR) / MINUTE)).padStart(2, '0')}`;
const every = (minutes: number) => (minutes % 60 === 0 ? `${minutes / 60} h` : `${minutes} min`);

/** The line a trigger shows in the task dialog. */
export function triggerLabel(t: Trigger): string {
    const limit = t.MaxRuntimeTicks ? `, limité à ${every(Math.round(t.MaxRuntimeTicks / MINUTE))}` : '';
    const day = DAYS.find(([d]) => d === t.DayOfWeek)?.[1];
    const text =
        t.Type === 'IntervalTrigger' ? `Toutes les ${every(Math.round((t.IntervalTicks ?? 0) / MINUTE))}`
        : t.Type === 'DailyTrigger' ? `Chaque jour à ${clock(t.TimeOfDayTicks)}`
        : t.Type === 'WeeklyTrigger' ? `Chaque ${day?.toLowerCase() ?? t.DayOfWeek} à ${clock(t.TimeOfDayTicks)}`
        : t.Type === 'StartupTrigger' ? 'Au démarrage du serveur'
        : t.Type;
    return text + limit;
}

/** Builds one trigger (type, time, day, interval, time limit) and hands it to `add`. */
export default function TriggerForm(props: { add: (trigger: Trigger) => void }) {
    const [type, setType] = createSignal('DailyTrigger');
    const [time, setTime] = createSignal('03:00');
    const [day, setDay] = createSignal('Sunday');
    const [interval, setInterval] = createSignal(60);
    const [limit, setLimit] = createSignal(0);

    const submit = (e: SubmitEvent) => {
        e.preventDefault();
        const [h, m] = time().split(':').map(Number);
        const trigger: Trigger = { Type: type() };
        if (type() === 'DailyTrigger' || type() === 'WeeklyTrigger') trigger.TimeOfDayTicks = (h * 60 + m) * MINUTE;
        if (type() === 'WeeklyTrigger') trigger.DayOfWeek = day();
        if (type() === 'IntervalTrigger') trigger.IntervalTicks = interval() * MINUTE;
        if (limit() > 0) trigger.MaxRuntimeTicks = limit() * HOUR;
        props.add(trigger);
    };

    return (
        <form class="grid gap-3 border-t border-line pt-4" onSubmit={submit}>
            <h3 class="font-medium">Ajouter un déclencheur</h3>
            <select class={field} aria-label="Type de déclencheur" onChange={(e) => setType(e.currentTarget.value)}>
                <For each={TYPES}>{([v, text]) => <option value={v} selected={v === type()}>{text}</option>}</For>
            </select>
            <Show when={type() === 'WeeklyTrigger'}>
                <select class={field} aria-label="Jour" onChange={(e) => setDay(e.currentTarget.value)}>
                    <For each={DAYS}>{([v, text]) => <option value={v} selected={v === day()}>{text}</option>}</For>
                </select>
            </Show>
            <Show when={type() === 'DailyTrigger' || type() === 'WeeklyTrigger'}>
                <input type="time" required class={field} aria-label="Heure" value={time()} onInput={(e) => setTime(e.currentTarget.value)} />
            </Show>
            <Show when={type() === 'IntervalTrigger'}>
                <select class={field} aria-label="Intervalle" onChange={(e) => setInterval(Number(e.currentTarget.value))}>
                    <For each={INTERVALS}>{(v) => <option value={v} selected={v === interval()}>{every(v)}</option>}</For>
                </select>
            </Show>
            <label class="grid gap-1 text-sm text-muted">
                Durée maximale en heures (0 = illimitée)
                <input type="number" min="0" step="0.5" class={field} value={limit()} onInput={(e) => setLimit(Number(e.currentTarget.value))} />
            </label>
            <button type="submit" class="focusable justify-self-start rounded bg-accent px-4 py-2 font-medium text-accent-on" data-nav>Ajouter</button>
        </form>
    );
}
