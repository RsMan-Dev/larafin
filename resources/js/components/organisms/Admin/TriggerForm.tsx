import { For, createSignal } from 'solid-js';
import type { DayOfWeek, Trigger, TriggerInput, TriggerKind } from '../../../api/types.gen';
import { t } from '../../../lib/i18n';

const MINUTE = 6e8; // ticks per minute
const HOUR = 60 * MINUTE;
const DAYS = (): [DayOfWeek, string][] => [
    ['Sunday', t('adminui.trigger.days.Sunday')],
    ['Monday', t('adminui.trigger.days.Monday')],
    ['Tuesday', t('adminui.trigger.days.Tuesday')],
    ['Wednesday', t('adminui.trigger.days.Wednesday')],
    ['Thursday', t('adminui.trigger.days.Thursday')],
    ['Friday', t('adminui.trigger.days.Friday')],
    ['Saturday', t('adminui.trigger.days.Saturday')],
];
const INTERVALS = [15, 30, 60, 120, 180, 240, 360, 480, 720, 1440];
const TYPES = (): [TriggerKind, string][] => [
    ['DailyTrigger', t('adminui.trigger.types.daily')],
    ['WeeklyTrigger', t('adminui.trigger.types.weekly')],
    ['IntervalTrigger', t('adminui.trigger.types.interval')],
    ['StartupTrigger', t('adminui.trigger.types.startup')],
];

const clock = (ticks = 0) => `${Math.floor(ticks / HOUR)}:${String(Math.floor((ticks % HOUR) / MINUTE)).padStart(2, '0')}`;
const every = (minutes: number) => (minutes % 60 === 0 ? t('adminui.trigger.hours', { n: minutes / 60 }) : t('adminui.trigger.minutes', { n: minutes }));

/** The line a trigger shows in the task dialog. */
export function triggerLabel(trigger: Trigger): string {
    const limit = trigger.MaxRuntimeTicks ? t('adminui.trigger.label.limited', { duration: every(Math.round(trigger.MaxRuntimeTicks / MINUTE)) }) : '';
    const text =
        trigger.Type === 'IntervalTrigger' ? t('adminui.trigger.label.every', { duration: every(Math.round((trigger.IntervalTicks ?? 0) / MINUTE)) })
        : trigger.Type === 'DailyTrigger' ? t('adminui.trigger.label.daily', { time: clock(trigger.TimeOfDayTicks) })
        : trigger.Type === 'WeeklyTrigger' ? t('adminui.trigger.label.weekly', { day: (DAYS().find(([d]) => d === trigger.DayOfWeek)?.[1] ?? trigger.DayOfWeek).toLowerCase(), time: clock(trigger.TimeOfDayTicks) })
        : t('adminui.trigger.types.startup');
    return text + limit;
}

/** Builds one trigger (type, time, day, interval, time limit) and hands it to `add`. */
export default function TriggerForm(props: { add: (trigger: TriggerInput) => void }) {
    const [type, setType] = createSignal<TriggerKind>('DailyTrigger');
    const [time, setTime] = createSignal('03:00');
    const [day, setDay] = createSignal<DayOfWeek>('Sunday');
    const [interval, setInterval] = createSignal(60);
    const [limit, setLimit] = createSignal(0);

    const submit = (e: SubmitEvent) => {
        e.preventDefault();
        const [h, m] = time().split(':').map(Number);
        const trigger: TriggerInput = { Type: type() };
        if (type() === 'DailyTrigger' || type() === 'WeeklyTrigger') trigger.TimeOfDayTicks = (h * 60 + m) * MINUTE;
        if (type() === 'WeeklyTrigger') trigger.DayOfWeek = day();
        if (type() === 'IntervalTrigger') trigger.IntervalTicks = interval() * MINUTE;
        if (limit() > 0) trigger.MaxRuntimeTicks = limit() * HOUR;
        props.add(trigger);
    };

    return (
        <form class="form-grid border-t border-line pt-4" onSubmit={submit}>
            <h3 class="form-section font-medium">{t('adminui.trigger.title')}</h3>
            <select class="wide w-full min-w-0" data-nav aria-label={t('adminui.trigger.triggerType')} onChange={(e) => setType(TYPES()[e.currentTarget.selectedIndex][0])}>
                <For each={TYPES()}>{([v, text]) => <option value={v} selected={v === type()}>{text}</option>}</For>
            </select>
            <div class="wide flex flex-wrap items-end -ml-3 -mb-3 *:ml-3 *:mb-3">
                {type() === 'WeeklyTrigger' && (
                    <select data-nav aria-label={t('adminui.trigger.dayOfWeek')} onChange={(e) => setDay(DAYS()[e.currentTarget.selectedIndex][0])}>
                        <For each={DAYS()}>{([v, text]) => <option value={v} selected={v === day()}>{text}</option>}</For>
                    </select>
                )}
                {(type() === 'DailyTrigger' || type() === 'WeeklyTrigger') && (
                    <input type="time" required data-nav aria-label={t('adminui.trigger.time')} value={time()} onInput={(e) => setTime(e.currentTarget.value)} />
                )}
                {type() === 'IntervalTrigger' && (
                    <select data-nav aria-label={t('adminui.trigger.interval')} onChange={(e) => setInterval(Number(e.currentTarget.value))}>
                        <For each={INTERVALS}>{(v) => <option value={v} selected={v === interval()}>{every(v)}</option>}</For>
                    </select>
                )}
            </div>
            <label class="form-field wide">
                {t('adminui.trigger.maxRuntime')}
                <input type="number" min="0" step="0.5" data-nav value={limit()} onInput={(e) => setLimit(Number(e.currentTarget.value))} />
            </label>
            <div class="form-actions">
                <button type="submit" class="primary" data-nav>{t('common.add')}</button>
            </div>
        </form>
    );
}
