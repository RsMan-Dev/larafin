import { router } from '../lib/inertia';
import { createSignal } from 'solid-js';
import { authToken, userId } from '../lib/api';
import { isItem } from '../lib/items';
import type { Entry } from '../lib/items';
import { Playback_progress, Playback_start, Playback_stopped } from '../api/apis/Playback';
import { Items_indexUsersByUserId } from '../api/apis/Items';
import { Playlists_entries } from '../api/apis/Playlists';
import { Shows_episodes, Shows_nextUp } from '../api/apis/Shows';
import type { Item, ItemsIndexUsersByUserIdData } from '../api/types.gen';
import { nativePlay } from '../platform/playLink';
import { remoteSession, sendCommand, sendPlay, sendState, target as remoteTarget } from './target';

export type PlayerState = { itemId?: string; paused: boolean; positionTicks: number; rate: number; volume?: number; muted?: boolean; buffering?: boolean; ended?: boolean };
export type Repeat = 'none' | 'all' | 'one';

type Listener = (state: PlayerState) => void;
const listeners = new Set<Listener>();

const TICKS = 10_000_000;
const QUEUE_KEY = 'larafin_queue';
const START_KEY = 'larafin_start';
const CONTAINERS = 'opus,webm|opus,mp3,aac,m4a|aac,m4b|aac,flac,webma,webm|webma,wav,ogg';
const FIELDS = 'PrimaryImageAspectRatio,MediaSources,Genres';
const REPEAT_MODE: Record<Repeat, string> = { none: 'RepeatNone', all: 'RepeatAll', one: 'RepeatOne' };

const [queue, setQueue] = createSignal<Item[]>([]);
const [index, setIndex] = createSignal(-1);
const [repeat, setRepeat] = createSignal<Repeat>('none');
const [shuffled, setShuffled] = createSignal(false);
let original: Item[] = [];

const audio = new Audio();
let video: HTMLVideoElement | null = null;
// The PlaySessionId of the video page's HLS stream, sent with its reports.
let videoSession: () => string | undefined = () => undefined;
// The media element commands go to: the video page's while it is mounted, else the audio queue's.
const target = (): HTMLMediaElement => video ?? audio;
/** The audio queue's element, and whether the video page holds the commands instead (AirPlay on the now-playing bar follows these). */
export const audioElement = audio;
export const videoAttached = () => video !== null;
// The element the commands go to, as a signal: the cast menu's AirPlay follows the video page's element while it is mounted.
const [commandMedia, setCommandMedia] = createSignal<HTMLMediaElement>(audio);
export const activeMedia = commandMedia;
const plain = (id: string) => id.replace(/-/g, '');

const fetchItems = (query: NonNullable<ItemsIndexUsersByUserIdData['query']>) =>
    Items_indexUsersByUserId({ path: { userId: userId() }, query: { fields: FIELDS, ...query } }).then((r): Entry[] => r.Items);

/** A show plays from its next unplayed episode on, like Jellyfin; all its episodes when none is next. */
const showEpisodes = async (seriesId: string): Promise<Item[]> => {
    const next = (await Shows_nextUp({ query: { seriesId, limit: 1 } })).Items[0]?.Id;
    const query = { fields: FIELDS, limit: 100, startItemId: next };
    return (await Shows_episodes({ path: { seriesId }, query })).Items;
};

/** Folders (album, playlist, artist, series…) stand for the playable items inside them. */
async function expand(ids: string[]): Promise<Item[]> {
    const items = ids.length ? await fetchItems({ ids: ids.join(',') }) : [];
    items.sort((a, b) => ids.indexOf(plain(a.Id)) - ids.indexOf(plain(b.Id)));
    const out: Item[] = [];
    for (const item of items) {
        if (item.Type === 'Playlist')
            out.push(...(await Playlists_entries({ path: { playlistId: item.Id }, query: { fields: FIELDS } })).Items);
        else if (item.Type === 'MusicArtist')
            out.push(...(await fetchItems({ artistIds: item.Id, recursive: true, includeItemTypes: 'Audio', sortBy: 'Album,ParentIndexNumber,IndexNumber,SortName' })).filter(isItem));
        else if (item.Type === 'Series') out.push(...(await showEpisodes(item.Id)));
        else if ('IsFolder' in item && item.IsFolder)
            out.push(...(await fetchItems({ parentId: item.Id, recursive: true, includeItemTypes: 'Audio,Episode,Movie,Video', sortBy: 'ParentIndexNumber,IndexNumber,SortName' })).filter(isItem));
        else if (isItem(item)) out.push(item);
    }
    return out;
}

const emit = (state: Partial<PlayerState>) => {
    Object.assign(player.state, state);
    listeners.forEach((fn) => fn(player.state));
};

const snapshot = () => {
    const el = target();
    emit({
        itemId: video ? player.state.itemId : queue()[index()]?.Id,
        paused: el.paused,
        positionTicks: Math.floor(el.currentTime * TICKS),
        rate: el.playbackRate,
        volume: el.volume,
        muted: el.muted,
    });
};

/** Playback reports of the audio queue (the video page reports through its own route). */
const report = (kind: 'Playing' | 'Playing/Progress' | 'Playing/Stopped', item = queue()[index()]) => {
    if (!item) return;
    const send = kind === 'Playing' ? Playback_start : kind === 'Playing/Progress' ? Playback_progress : Playback_stopped;
    void send({
        body: {
            ItemId: item.Id,
            MediaSourceId: item.Id,
            PositionTicks: Math.floor(audio.currentTime * TICKS),
            IsPaused: audio.paused,
            PlayMethod: 'DirectPlay',
            CanSeek: true,
            VolumeLevel: Math.round(audio.volume * 100),
            IsMuted: audio.muted,
            RepeatMode: REPEAT_MODE[repeat()],
            PlaybackOrder: shuffled() ? 'Shuffle' : 'Default',
            PlaySessionId: videoSession(),
            NowPlayingQueue: queue().map((x, n) => ({ Id: x.Id, PlaylistItemId: `${x.Id}-${n}` })),
        },
    }).catch(() => undefined);
};

const load = (i: number, startTicks = 0) => {
    const item = queue()[i];
    if (!item) return;
    report('Playing/Stopped');
    setIndex(i);
    // An audio element sends no Authorization header: the token goes in the URL (`ApiKey`; `api_key` is legacy only).
    audio.src = `/Audio/${item.Id}/universal?${new URLSearchParams({ UserId: userId(), Container: CONTAINERS, TranscodingContainer: 'mp3', TranscodingProtocol: 'http', AudioCodec: 'mp3', ApiKey: authToken() })}`;
    if (startTicks) audio.addEventListener('loadedmetadata', () => (audio.currentTime = startTicks / TICKS), { once: true });
    void audio.play().catch(() => undefined);
    report('Playing', item);
    snapshot();
};

const clear = () => {
    report('Playing/Stopped');
    audio.removeAttribute('src');
    audio.load();
    original = [];
    setQueue([]);
    setIndex(-1);
    setShuffled(false);
    emit({ itemId: undefined, paused: true, positionTicks: 0 });
};

const advance = () => {
    if (repeat() === 'one') {
        audio.currentTime = 0;
        return void audio.play().catch(() => undefined);
    }
    if (index() + 1 < queue().length) return load(index() + 1);
    if (repeat() === 'all' && queue().length) return load(0);
    clear();
};

let lastReport = 0;
audio.addEventListener('ended', () => {
    emit({ ended: true });
    advance();
});
audio.addEventListener('waiting', () => emit({ buffering: true }));
audio.addEventListener('playing', () => emit({ buffering: false, ended: false }));
for (const ev of ['play', 'pause', 'ratechange', 'volumechange', 'durationchange'])
    audio.addEventListener(ev, () => {
        if (video) return;
        snapshot();
        if (['play', 'pause', 'volumechange'].includes(ev)) report('Playing/Progress');
    });
audio.addEventListener('timeupdate', () => {
    if (video) return;
    snapshot();
    if (Date.now() - lastReport > 10_000) {
        lastReport = Date.now();
        report('Playing/Progress');
    }
});

const shuffle = <T>(list: T[]) => {
    const out = list.slice();
    for (let i = out.length - 1; i > 0; i--) {
        const j = Math.floor(Math.random() * (i + 1));
        [out[i], out[j]] = [out[j], out[i]];
    }
    return out;
};

/** The one playing session, driven by the player page and by remote callers (SyncPlay, session remote control). */
let armed = false;
// Media keys and the system media panel matter only once something plays.
const arm = () => {
    if (armed) return;
    armed = true;
    void import('../input/keys').then((m) => m.installKeys());
    void import('../platform/mediaSession').then((m) => m.installMediaSession());
};

export const player = {
    state: { paused: true, positionTicks: 0, rate: 1 } as PlayerState,
    /** Items or folders by id: audio goes to the persistent queue, video opens the player page. */
    /** Optional hook (SyncPlay): returning true takes over the launch. */
    intercept: undefined as ((itemIds: string[], startTicks: number) => boolean) | undefined,
    async play(itemIds: string[], startTicks = 0, startIndex = 0) {
        if (remoteTarget()) return sendPlay(itemIds, { startTicks, startIndex });
        if (player.intercept?.(itemIds, startTicks)) return;
        arm();
        const items = await expand(itemIds.map(plain));
        if (!items.length) return;
        if (items[0].MediaType === 'Video' && nativePlay(items.map((i) => i.Id), startTicks)) return;
        if (items[0].MediaType !== 'Audio') {
            sessionStorage.setItem(QUEUE_KEY, JSON.stringify(items.map((i) => plain(i.Id))));
            sessionStorage.setItem(START_KEY, JSON.stringify({ id: plain(items[0].Id), ticks: startTicks }));
            // From a player (remote control, SyncPlay): one player in the history, as jellyfin-web.
            return void router.visit(`/web/items/${items[0].Id}/play`, {
                replace: location.pathname.endsWith('/play'),
            });
        }
        const songs = items.filter((i) => i.MediaType === 'Audio');
        original = songs;
        setShuffled(false);
        setQueue(songs);
        load(startIndex, startTicks);
    },
    /** Appends (or inserts after the current one) to the audio queue; starts it when idle. */
    async enqueue(itemIds: string[], next = false) {
        if (remoteTarget()) return sendPlay(itemIds, { command: next ? 'PlayNext' : 'PlayLast' });
        const items = (await expand(itemIds.map(plain))).filter((i) => i.MediaType === 'Audio');
        if (!items.length) return;
        if (index() < 0) return player.play(itemIds);
        const at = next ? index() + 1 : queue().length;
        setQueue([...queue().slice(0, at), ...items, ...queue().slice(at)]);
        original = [...original, ...items];
    },
    playNext: (itemIds: string[]) => player.enqueue(itemIds, true),
    clearQueue: clear,
    pause: () => (remoteTarget() ? sendState('Pause') : target().pause()),
    unpause: () => (remoteTarget() ? sendState('Unpause') : void target().play().catch(() => undefined)),
    togglePause: () => (remoteTarget() ? sendState('PlayPause') : target().paused ? player.unpause() : player.pause()),
    seek: (ticks: number) => (remoteTarget() ? sendState('Seek', ticks) : (target().currentTime = ticks / TICKS)),
    setRate: (rate: number) => (target().playbackRate = rate),
    setVolume(v: number) {
        if (remoteTarget()) return sendCommand('SetVolume', { Volume: Math.round(v * 100) });
        target().volume = Math.min(1, Math.max(0, v));
        target().muted = false;
    },
    setMuted: (m: boolean) => (remoteTarget() ? sendCommand(m ? 'Mute' : 'Unmute') : (target().muted = m)),
    /** Next / previous track of the audio queue (a video page handles its own). */
    next() {
        if (remoteTarget()) return sendState('NextTrack');
        if (!video && index() >= 0) advance();
    },
    previous() {
        if (remoteTarget()) return sendState('PreviousTrack');
        if (video || index() < 0) return;
        if (audio.currentTime > 3 || index() === 0) audio.currentTime = 0;
        else load(index() - 1);
    },
    stop() {
        if (remoteTarget()) return sendState('Stop');
        if (video) return video.pause();
        clear();
    },
    jump: (i: number) => load(i),
    remove(i: number) {
        const gone = queue()[i];
        if (!gone) return;
        original = original.filter((x) => x !== gone);
        setQueue(queue().filter((_, n) => n !== i));
        if (i === index()) {
            // the playing track left: its successor takes the same index
            setIndex(i - 1);
            if (queue().length) advance();
            else clear();
        } else if (i < index()) setIndex(index() - 1);
    },
    move(from: number, to: number) {
        const list = queue().slice();
        const playing = list[index()];
        list.splice(to, 0, ...list.splice(from, 1));
        setQueue(list);
        setIndex(list.indexOf(playing));
    },
    toggleShuffle() {
        if (remoteTarget()) return sendCommand('SetShuffleQueue', { ShuffleMode: remoteSession()?.PlayState?.PlaybackOrder === 'Shuffle' ? 'Sorted' : 'Shuffle' });
        const playing = queue()[index()];
        if (!shuffled()) {
            original = queue();
            setQueue(playing ? [playing, ...shuffle(queue().filter((x) => x !== playing))] : shuffle(queue()));
        } else setQueue(original.filter((x) => queue().includes(x)));
        setIndex(queue().indexOf(playing));
        setShuffled(!shuffled());
    },
    setRepeat: (m: Repeat) => setRepeat(m),
    cycleRepeat() {
        if (remoteTarget()) {
            const mode = remoteSession()?.PlayState?.RepeatMode;
            return sendCommand('SetRepeatMode', { RepeatMode: mode === 'RepeatNone' ? 'RepeatAll' : mode === 'RepeatAll' ? 'RepeatOne' : 'RepeatNone' });
        }
        setRepeat(repeat() === 'none' ? 'all' : repeat() === 'all' ? 'one' : 'none');
    },
    /** The video page hands its element over so remote commands reach it; returns the detach. */
    attachVideo(el: HTMLVideoElement, itemId: string, session: () => string | undefined) {
        arm();
        if (index() >= 0) clear();
        video = el;
        setCommandMedia(el);
        videoSession = session;
        emit({ itemId });
        const events = ['timeupdate', 'play', 'pause', 'ratechange', 'volumechange'];
        const waiting = () => emit({ buffering: true });
        const playing = () => emit({ buffering: false, ended: false });
        const ended = () => emit({ ended: true });
        events.forEach((ev) => el.addEventListener(ev, snapshot));
        el.addEventListener('waiting', waiting);
        el.addEventListener('playing', playing);
        el.addEventListener('ended', ended);
        return () => {
            events.forEach((ev) => el.removeEventListener(ev, snapshot));
            el.removeEventListener('waiting', waiting);
            el.removeEventListener('playing', playing);
            el.removeEventListener('ended', ended);
            if (video === el) {
                video = null;
                setCommandMedia(audio);
            }
            videoSession = () => undefined;
            emit({ itemId: undefined, paused: true, positionTicks: 0 });
        };
    },
    /** The start position asked of `play` for this video, read once. */
    takeStart(id: string): number {
        const saved = JSON.parse(sessionStorage.getItem(START_KEY) ?? 'null') as { id: string; ticks: number } | null;
        sessionStorage.removeItem(START_KEY);
        return saved?.id === plain(id) ? saved.ticks : 0;
    },
    queue,
    index,
    repeat,
    shuffled,
    current: () => queue()[index()],
    duration: () => audio.duration || 0,
    subscribe(fn: Listener) {
        listeners.add(fn);
        return () => listeners.delete(fn);
    },
    emit,
};
