import { createSignal } from 'solid-js';
import { Syncplay_buffering, Syncplay_index, Syncplay_join, Syncplay_pause, Syncplay_ready, Syncplay_seek, Syncplay_setNewQueue, Syncplay_unpause } from '../../../api/apis/Syncplay';
import type { GroupInfo } from '../../../api/types.gen';
import { player } from '../../../player/controller';
import { settings } from './settings';
import { t } from '../../../lib/i18n';

type Entry = { ItemId: string; PlaylistItemId: string };
type Queue = { Reason: string; Playlist: Entry[]; PlayingItemIndex: number; StartPositionTicks: number };
type Command = { Command: string; When: string; PositionTicks: number };

const TICKS = 10_000;
/** Reasons for which the playing item restarts from the queue's position. */
const RELOAD = ['NewPlaylist', 'SetCurrentItem', 'NextItem', 'PreviousItem'];
const DENIED: Record<string, string> = {
    GroupDoesNotExist: 'app.syncplay.groupGone',
    CreateGroupDenied: 'app.syncplay.createDenied',
    JoinGroupDenied: 'app.syncplay.joinDenied',
    LibraryAccessDenied: 'app.syncplay.libraryDenied',
};

const [group, setGroup] = createSignal<GroupInfo | null>(null);
const [notice, setNotice] = createSignal('');
export { group, notice };

export const post = (sent: Promise<unknown>) => sent.catch(() => {});
export const groups = () => Syncplay_index().catch(() => []);
export const join = (id: string) => post(Syncplay_join({ body: { GroupId: id } }));

let queue: Queue | undefined;
/** Server position at `at` (ms), while the group plays. */
let anchor = { at: 0, ticks: 0, playing: false };
/** Local player events before this time are our own doing, not the user's. */
let quiet = 0;
let timer: ReturnType<typeof setTimeout> | undefined;
let correcting = false;

const mute = (ms = 800) => (quiet = Date.now() + ms);
const current = () => queue?.Playlist[queue.PlayingItemIndex]?.ItemId;

let noticeTimer: ReturnType<typeof setTimeout> | undefined;
function toast(text: string) {
    clearTimeout(noticeTimer);
    setNotice(text);
    noticeTimer = setTimeout(() => setNotice(''), 4000);
}

async function load(q: Queue) {
    const ids = q.Playlist.map((e) => e.ItemId);
    const id = current();
    if (!id) return;
    post(Syncplay_buffering({ body: {} }));
    mute(3000);
    if (player.state.itemId === id) player.seek(q.StartPositionTicks);
    else await player.play(ids.slice(q.PlayingItemIndex), q.StartPositionTicks);
    // the group starts with an Unpause command once every member is ready
    player.pause();
    anchor = { at: Date.now(), ticks: q.StartPositionTicks, playing: false };
    mute();
    post(Syncplay_ready({ body: {} }));
}

function run(c: Command) {
    const at = Date.parse(c.When);
    const late = Math.max(0, Date.now() - at);
    clearTimeout(timer);
    mute();
    if (c.Command === 'Unpause') {
        anchor = { at, ticks: c.PositionTicks, playing: true };
        player.seek(c.PositionTicks + late * TICKS);
        timer = setTimeout(() => (mute(), player.unpause()), Math.max(0, at - Date.now()));
        return;
    }
    player.pause();
    player.seek(c.PositionTicks);
    anchor = { at: Date.now(), ticks: c.PositionTicks, playing: false };
    if (c.Command === 'Seek') post(Syncplay_ready({ body: {} }));
}

function update(type: string, data: any) {
    if (type === 'GroupJoined') setGroup(data);
    else if (type === 'GroupLeft' || type === 'NotInGroup') {
        setGroup(null);
        queue = undefined;
        clearTimeout(timer);
        anchor.playing = false;
    } else if (type === 'UserJoined' || type === 'UserLeft') {
        const joined = type === 'UserJoined';
        toast(t(joined ? 'app.syncplay.userJoined' : 'app.syncplay.userLeft', { user: data }));
        setGroup((g) => g && { ...g, Participants: joined ? [...g.Participants, data] : g.Participants.filter((p) => p !== data) });
    } else if (type === 'StateUpdate') setGroup((g) => g && { ...g, State: data.State });
    else if (type === 'PlayQueue') {
        const reload = RELOAD.includes(data.Reason) || current() !== player.state.itemId;
        queue = data;
        if (reload) void load(data);
    } else if (DENIED[type]) toast(t(DENIED[type]));
}

// The user's own gestures, seen as changes of the player's state, go to the group.
let last = { paused: true, ticks: 0, at: 0, item: undefined as string | undefined };
player.subscribe((s) => {
    const before = last;
    const now = Date.now();
    last = { paused: s.paused, ticks: s.positionTicks, at: now, item: s.itemId };
    if (!group() || now < quiet) return;
    if (s.itemId && s.itemId !== before.item && s.itemId !== current()) {
        mute(3000);
        void post(Syncplay_setNewQueue({ body: { PlayingQueue: [s.itemId], PlayingItemPosition: 0, StartPositionTicks: s.positionTicks } }));
    } else if (s.paused !== before.paused) void post(s.paused ? Syncplay_pause() : Syncplay_unpause());
    else if (Math.abs(s.positionTicks - before.ticks - (before.paused ? 0 : (now - before.at) * TICKS * s.rate)) > 2000 * TICKS) {
        void post(Syncplay_seek({ body: { PositionTicks: s.positionTicks } }));
    }
});

/** Speed up or slow down for a while, or jump, so the player rejoins the group's position. */
function correct() {
    const s = player.state;
    if (!group() || correcting || s.paused || !anchor.playing || Date.now() < Math.max(quiet, anchor.at)) return;
    const expected = anchor.ticks + (Date.now() - anchor.at + settings.extraTimeOffset) * TICKS;
    const diff = (expected - s.positionTicks) / TICKS;
    const gap = Math.abs(diff);
    const wait = (ms: number, done?: () => void) => {
        correcting = true;
        setTimeout(() => ((correcting = false), done?.()), ms);
    };
    if (settings.useSpeedToSync && gap >= settings.minDelaySpeedToSync && gap < settings.maxDelaySpeedToSync) {
        mute(settings.speedToSyncDuration + 500);
        player.setRate(Math.min(2, Math.max(0.5, 1 + diff / settings.speedToSyncDuration)));
        wait(settings.speedToSyncDuration, () => (mute(), player.setRate(1)));
    } else if (settings.useSkipToSync && gap >= settings.minDelaySkipToSync) {
        mute();
        player.seek(expected);
        wait(2000);
    }
}

let socket: WebSocket | undefined;
let ping: ReturnType<typeof setInterval> | undefined;
let keep: ReturnType<typeof setInterval> | undefined;
let retry: ReturnType<typeof setTimeout> | undefined;
let delay = 5000;

/** Opens the session's socket (idempotent); reopened after a loss, waiting longer after each failed try. */
export function connect(token: string) {
    clearTimeout(retry);
    if (socket) return;
    const ws = (socket = new WebSocket(`${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/socket?ApiKey=${encodeURIComponent(token)}`));
    ping = setInterval(correct, 1000);
    ws.onopen = () => (delay = 5000);
    ws.onmessage = (e) => {
        const m = JSON.parse(e.data);
        if (m.MessageType === 'SyncPlayCommand') run(m.Data);
        else if (m.MessageType === 'SyncPlayGroupUpdate') update(m.Data.Type, m.Data.Data);
        else if (m.MessageType === 'ForceKeepAlive') {
            ws.send('{"MessageType":"KeepAlive"}');
            clearInterval(keep);
            keep = setInterval(() => ws.readyState === 1 && ws.send('{"MessageType":"KeepAlive"}'), (m.Data / 2) * 1000);
        }
    };
    ws.onclose = () => {
        socket = undefined;
        clearInterval(ping);
        clearInterval(keep);
        setGroup(null);
        retry = setTimeout(() => connect(token), delay);
        delay = Math.min(delay * 2, 60_000);
    };
}

/** Closes the socket for good: signed out, or SyncPlay no longer allowed. */
export function disconnect() {
    clearTimeout(retry);
    const ws = socket;
    if (!ws) return;
    ws.onclose = null;
    socket = undefined;
    clearInterval(ping);
    clearInterval(keep);
    setGroup(null);
    ws.close();
}
