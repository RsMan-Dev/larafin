import { For, Show, createSignal, lazy, onMount } from 'solid-js';
import Icon from '../../atoms/Icon';
const RecordingDialog = lazy(() => import('./RecordingDialog'));
import { day, hour, refresh, seriesTimers, timers } from './data';
import type { SeriesTimer, Timer } from './data';

/** The "Planning" tab: the booked recordings by day; a click edits or cancels one. */
export function Schedule() {
    const [open, setOpen] = createSignal<Timer>();
    onMount(() => void refresh());
    const days = () => {
        const groups = new Map<string, Timer[]>();
        for (const t of timers()) (groups.get(day(t.StartDate)) ?? groups.set(day(t.StartDate), []).get(day(t.StartDate))!).push(t);
        return [...groups];
    };
    return (
        <>
            <Show when={timers().length === 0}>
                <p class="mt-16 text-center text-lg text-muted">Aucun enregistrement programmé</p>
            </Show>
            <For each={days()}>
                {([label, items]) => (
                    <section class="mb-6">
                        <h2 class="section-title capitalize">{label}</h2>
                        <div class="grid gap-2" style={{ 'grid-template-columns': 'repeat(auto-fill, minmax(22rem, 1fr))' }}>
                            <For each={items}>
                                {(t) => (
                                    <button type="button" class="bare surface focusable flex w-full items-center space-x-3 p-3 text-left" data-nav onPointerEnter={() => RecordingDialog.preload()} onFocus={() => RecordingDialog.preload()} onClick={() => setOpen(t)}>
                                        <Icon name="fiber_manual_record" class={t.Status === 'InProgress' ? 'text-red-500' : 'text-muted'} />
                                        <span class="min-w-0">
                                            <span class="block truncate font-semibold">{t.Name}</span>
                                            <span class="block truncate text-xs text-muted">
                                                {hour(t.StartDate)} - {hour(t.EndDate)} {t.ChannelName}
                                            </span>
                                        </span>
                                    </button>
                                )}
                            </For>
                        </div>
                    </section>
                )}
            </For>
            <Show when={open()}>{(t) => <RecordingDialog timer={t()} onClose={() => setOpen(undefined)} />}</Show>
        </>
    );
}

/** The "Séries" tab: the series rules; a click edits or cancels one. */
export function SeriesRules() {
    const [open, setOpen] = createSignal<SeriesTimer>();
    onMount(() => void refresh());
    return (
        <>
            <Show when={seriesTimers().length === 0}>
                <p class="mt-16 text-center text-lg text-muted">Aucune série programmée</p>
            </Show>
            <div class="grid gap-2" style={{ 'grid-template-columns': 'repeat(auto-fill, minmax(22rem, 1fr))' }}>
                <For each={seriesTimers()}>
                    {(s) => (
                        <button type="button" class="bare surface focusable flex w-full items-center space-x-3 p-3 text-left" data-nav onPointerEnter={() => RecordingDialog.preload()} onFocus={() => RecordingDialog.preload()} onClick={() => setOpen(s)}>
                            <Icon name="video_library" class="text-muted" />
                            <span class="min-w-0">
                                <span class="block truncate font-semibold">{s.Name}</span>
                                <span class="block truncate text-xs text-muted">
                                    {s.RecordAnyChannel ? 'Toutes les chaînes' : s.ChannelName} - {s.RecordNewOnly ? 'Nouveaux épisodes' : 'Tous les épisodes'}
                                </span>
                            </span>
                        </button>
                    )}
                </For>
            </div>
            <Show when={open()}>{(s) => <RecordingDialog series={s()} onClose={() => setOpen(undefined)} />}</Show>
        </>
    );
}
