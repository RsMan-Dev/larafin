import { For, Show, createEffect, createMemo, createResource, createSignal, lazy, on } from 'solid-js';
import { LiveTv_searchPrograms } from '../../../api/apis/LiveTv';
import Icon from '../../atoms/Icon';
const ProgramDialog = lazy(() => import('./ProgramDialog'));
import { airing, channels, day, hour, refresh, timerOf, watch } from './data';
import { listItems } from '../../../lib/items';
import { t } from '../../../lib/i18n';
import type { Program } from './data';

/** Pixels per minute: an hour is 192 px wide. */
const PX = 3.2;
const MINUTE = 60_000;
const PAGE = 50;

const midnight = (offset: number) => {
    const d = new Date();
    d.setHours(0, 0, 0, 0);
    d.setDate(d.getDate() + offset);
    return d.getTime();
};

/** The "Guide" tab: a day of programmes per channel on a time axis. */
export default function Guide() {
    const [offset, setOffset] = createSignal(0);
    const [shown, setShown] = createSignal(PAGE);
    const [open, setOpen] = createSignal<Program>();
    const [all] = createResource(channels);
    const start = () => midnight(offset());
    const visible = createMemo(() => (all() ?? []).slice(0, shown()));
    void refresh();

    // "More channels" asks only for the new ones: the day's programmes already in are kept.
    let fetchedDay = NaN;
    let have = 0;
    const [guide] = createResource(
        () => [visible(), start()] as const,
        async ([chans, from], { value }: { value?: Program[] }): Promise<Program[]> => {
            const same = from === fetchedDay;
            const before = same ? (value ?? []) : [];
            const ids = chans.slice(same ? have : 0).map((c) => c.Id);
            fetchedDay = from;
            have = chans.length;
            if (!ids.length) return before;
            const got = await listItems(LiveTv_searchPrograms({ body: { ChannelIds: ids, MinEndDate: new Date(from).toISOString(), MaxStartDate: new Date(from + 86_400_000).toISOString() } }));
            return [...before, ...got];
        },
    );
    let scroller!: HTMLDivElement;
    // Today opens on the current half-hour, another day at its start.
    createEffect(on(offset, (o) => (scroller.scrollLeft = o === 0 ? Math.max(((Date.now() - start()) / MINUTE - 30) * PX, 0) : 0)));
    const byChannel = createMemo(() => {
        const map = new Map<string, Program[]>();
        for (const p of guide() ?? []) {
            const id = p.ChannelId ?? '';
            (map.get(id) ?? map.set(id, []).get(id)!).push(p);
        }
        return map;
    });
    const place = (p: Program) => {
        const from = Math.max(Date.parse(p.StartDate), start());
        const to = Math.min(Date.parse(p.EndDate), midnight(offset() + 1));
        return { left: `${((from - start()) / MINUTE) * PX}px`, width: `${Math.max(((to - from) / MINUTE) * PX - 2, 4)}px` };
    };

    return (
        <>
            <div class="mb-3 flex flex-wrap space-x-2">
                <For each={Array.from({ length: 7 }, (_, i) => i)}>
                    {(i) => (
                        <button
                            type="button"
                            class="nav-link"
                            data-nav
                            aria-pressed={offset() === i}
                            onClick={() => setOffset(i)}
                        >
                            {day(new Date(midnight(i)).toISOString())}
                        </button>
                    )}
                </For>
            </div>
            <div ref={(el) => (scroller = el)} class="scroller overflow-x-auto">
                <div class="relative" style={{ width: `${24 * 60 * PX + 160}px` }}>
                    <ul class="flex h-8 pl-40 text-xs text-muted">
                        <For each={Array.from({ length: 24 }, (_, h) => h)}>
                            {(h) => <li class="shrink-0" style={{ width: `${60 * PX}px` }}>{hour(new Date(start() + h * 3_600_000).toISOString())}</li>}
                        </For>
                    </ul>
                    <For each={visible()}>
                        {(c) => (
                            <div class="relative mb-1 flex h-16">
                                <button
                                    type="button"
                                    class="bare focusable surface sticky left-0 z-10 flex w-40 shrink-0 items-center space-x-2 px-2 text-left text-sm"
                                    data-nav
                                    onClick={() => void watch(c.Id)}
                                >
                                    <Icon name="play_arrow" size={18} class="shrink-0 text-muted" />
                                    <span class="truncate">{[c.ChannelNumber, c.Name].filter(Boolean).join(' ')}</span>
                                </button>
                                <div class="relative h-16 flex-1">
                                    <For each={byChannel().get(c.Id)}>
                                        {(p) => (
                                            <button
                                                type="button"
                                                class={`bare focusable absolute top-0 flex h-16 flex-col justify-center overflow-hidden rounded-lg px-2 text-left text-xs ${airing(p) ? 'bg-accent-deep/60' : 'bg-white/10'}`}
                                                style={place(p)}
                                                data-nav
                                                onPointerEnter={() => ProgramDialog.preload()}
                                                onFocus={() => ProgramDialog.preload()}
                                                onClick={() => setOpen(p)}
                                            >
                                                <span class="truncate font-semibold">
                                                    <Show when={timerOf(p)}>
                                                        <Icon name="fiber_manual_record" size={12} class="mr-1 text-red-500" />
                                                    </Show>
                                                    {p.Name}
                                                </span>
                                                <span class="truncate text-muted">{p.EpisodeTitle}</span>
                                            </button>
                                        )}
                                    </For>
                                </div>
                            </div>
                        )}
                    </For>
                </div>
            </div>
            {(all()?.length ?? 0) > shown() && (
                <button type="button" class="mt-3" data-nav onClick={() => setShown((n) => n + PAGE)}>
                    {t('library.livetv.moreChannels')}
                </button>
            )}
            <Show when={open()}>{(p) => <ProgramDialog program={p()} onClose={() => setOpen(undefined)} />}</Show>
        </>
    );
}
