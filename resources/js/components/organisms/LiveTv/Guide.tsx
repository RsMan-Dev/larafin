import { For, Show, createMemo, createResource, createSignal, lazy } from 'solid-js';
import { api, userId } from '../../../lib/api';
import Icon from '../../atoms/Icon';
const ProgramDialog = lazy(() => import('./ProgramDialog'));
import { airing, channels, day, hour, refresh, timerOf, watch } from './data';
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
    const end = () => midnight(offset() + 1);
    const visible = createMemo(() => (all() ?? []).slice(0, shown()));
    void refresh();

    const [guide] = createResource(
        () => [visible().map((c) => c.Id), start()] as const,
        ([ids, from]) =>
            ids.length === 0
                ? Promise.resolve([] as Program[])
                : api<{ Items: Program[] }>('/LiveTv/Programs', {
                      method: 'POST',
                      body: { UserId: userId(), ChannelIds: ids, MinEndDate: new Date(from).toISOString(), MaxStartDate: new Date(from + 86_400_000).toISOString() },
                  }).then((r) => r.Items, () => []),
    );
    const byChannel = createMemo(() => {
        const map = new Map<string, Program[]>();
        for (const p of guide() ?? []) (map.get(p.ChannelId) ?? map.set(p.ChannelId, []).get(p.ChannelId)!).push(p);
        return map;
    });
    const place = (p: Program) => {
        const from = Math.max(Date.parse(p.StartDate), start());
        const to = Math.min(Date.parse(p.EndDate), end());
        return { left: `${((from - start()) / MINUTE) * PX}px`, width: `${Math.max(((to - from) / MINUTE) * PX - 2, 4)}px` };
    };
    const jumpToNow = (el: HTMLElement) => queueMicrotask(() => (el.scrollLeft = offset() === 0 ? Math.max(((Date.now() - start()) / MINUTE - 30) * PX, 0) : 0));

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
            <div ref={jumpToNow} class="scroller overflow-x-auto">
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
            <Show when={(all()?.length ?? 0) > shown()}>
                <button type="button" class="mt-3" data-nav onClick={() => setShown((n) => n + PAGE)}>
                    Plus de chaînes
                </button>
            </Show>
            <Show when={open()}>{(p) => <ProgramDialog program={p()} onClose={() => setOpen(undefined)} />}</Show>
        </>
    );
}
