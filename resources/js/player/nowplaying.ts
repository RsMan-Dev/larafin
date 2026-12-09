import { createMemo, createResource, createRoot, createSignal } from 'solid-js';
import { Items_indexUsersByUserId } from '../api/apis/Items';
import { userId } from '../lib/api';
import { isItem } from '../lib/items';
import type { Entry as Listed } from '../lib/items';
import type { Item } from '../api/types.gen';
import { player } from './controller';
import { remoteSession, sendPlay, sendState, target } from './target';
import type { Session } from './target';

export type NowPlaying = {
    remote: boolean;
    item?: Item;
    paused: boolean;
    positionTicks: number;
    runtimeTicks: number;
    volume?: number;
    muted: boolean;
    repeat: 'none' | 'all' | 'one';
    shuffled: boolean;
    canSeek: boolean;
    queue: Item[];
    index: number;
};

type Entry = { Id: string; PlaylistItemId: string };

const plain = (id: string) => id.replace(/-/g, '');
const REPEAT: Record<string, NowPlaying['repeat']> = { RepeatAll: 'all', RepeatOne: 'one' };

// player.state is a plain object mutated in place: a copy per emit makes it a signal.
const [local, setLocal] = createSignal({ ...player.state });
player.subscribe((s) => setLocal({ ...s }));

// Keyed on the id list: session frames repeat the same list, so they do not refetch.
const [found] = createResource(
    () => (remoteSession()?.NowPlayingQueue ?? []).map((e) => e.Id).join(',') || null,
    (ids) => Items_indexUsersByUserId({ path: { userId: userId() }, query: { ids, fields: 'PrimaryImageAspectRatio' } }).then((r): Listed[] => r.Items),
);

const entries = (s: Session): Entry[] => s.NowPlayingQueue ?? [];

const curIndex = (s: Session, es: Entry[]) => {
    const byEntry = es.findIndex((e) => e.PlaylistItemId === s.PlaylistItemId);
    return byEntry >= 0 ? byEntry : es.findIndex((e) => plain(e.Id) === plain(s.NowPlayingItem?.Id ?? ''));
};

/** Play the ids of `es` from `at`; an empty list stops the remote session instead. */
const playList = (es: Entry[], at: number) =>
    es.length ? sendPlay(es.map((e) => e.Id), { startIndex: Math.max(0, at) }) : sendState('Stop');

function compute(): NowPlaying {
    const s = remoteSession();
    if (target()) {
        const item = s?.NowPlayingItem ?? undefined;
        const es = s ? entries(s) : [];
        const got = (found.error ? undefined : found()) ?? [];
        const queue: Item[] = es.length
            ? es.flatMap((e) => {
                  const hit = got.find((i) => plain(i.Id) === plain(e.Id));
                  return hit && isItem(hit) ? [{ ...hit, PlaylistItemId: e.PlaylistItemId }] : [];
              })
            : item
              ? [item]
              : [];
        return {
            remote: true,
            item,
            paused: !!s?.PlayState?.IsPaused,
            positionTicks: s?.PlayState?.PositionTicks ?? 0,
            runtimeTicks: item?.RunTimeTicks ?? 0,
            volume: s?.PlayState?.VolumeLevel ?? undefined,
            muted: !!s?.PlayState?.IsMuted,
            repeat: REPEAT[s?.PlayState?.RepeatMode ?? ''] ?? 'none',
            shuffled: s?.PlayState?.PlaybackOrder === 'Shuffle',
            canSeek: !!s?.PlayState?.CanSeek,
            queue,
            index: es.length ? curIndex(s!, es) : item ? 0 : -1,
        };
    }
    const st = local();
    const item = player.current();
    return {
        remote: false,
        item,
        paused: st.paused,
        positionTicks: st.positionTicks,
        runtimeTicks: player.duration() * 1e7,
        volume: st.volume === undefined ? undefined : st.volume * 100,
        muted: !!st.muted,
        repeat: player.repeat(),
        shuffled: player.shuffled(),
        canSeek: item !== undefined,
        queue: player.queue(),
        index: player.index(),
    };
}

type Queued = Item & { PlaylistItemId?: string };
const sameQueue = (a: Queued[], b: Queued[]) =>
    a.length === b.length && a.every((x, i) => x.Id === b[i].Id && x.PlaylistItemId === b[i].PlaylistItemId);
const EQUALS: Partial<{ [K in keyof NowPlaying]: (a: NowPlaying[K], b: NowPlaying[K]) => boolean }> = {
    item: (a, b) => a?.Id === b?.Id,
    queue: sameQueue,
};

// One memo per field: a time update changes the position alone, and the queue and the item keep their identity.
const view = createRoot(() => {
    const all = createMemo(compute);
    const out = {} as NowPlaying;
    for (const key of Object.keys(all()) as (keyof NowPlaying)[]) {
        const field = createMemo(() => all()[key], undefined, { equals: (EQUALS[key] as ((a: unknown, b: unknown) => boolean) | undefined) ?? ((a, b) => a === b) });
        Object.defineProperty(out, key, { get: field, enumerable: true });
    }
    return out;
});

/** What plays, here or on the controlled session; each field is its own signal. */
export const nowPlaying = (): NowPlaying => view;

// The server has no move or remove command: a remote queue is replaced whole by a PlayNow.
export const queueOps = {
    jump(i: number) {
        if (!target()) return player.jump(i);
        const s = remoteSession();
        if (s) void playList(entries(s), i);
    },
    move(from: number, to: number) {
        if (!target()) return player.move(from, to);
        const s = remoteSession();
        if (!s) return;
        const es = entries(s).slice();
        const playing = es[curIndex(s, es)];
        es.splice(to, 0, ...es.splice(from, 1));
        void playList(es, es.indexOf(playing));
    },
    remove(i: number) {
        if (!target()) return player.remove(i);
        const s = remoteSession();
        if (!s) return;
        const es = entries(s);
        const c = curIndex(s, es);
        const next = es.filter((_, n) => n !== i);
        void playList(next, i === c ? Math.min(i, next.length - 1) : c > i ? c - 1 : c);
    },
    clear() {
        if (!target()) return player.clearQueue();
        void sendState('Stop');
    },
};
