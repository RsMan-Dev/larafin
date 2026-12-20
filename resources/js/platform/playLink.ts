import { Items_indexUsersByUserId, Items_showForUser } from '../api/apis/Items';
import { Shows_episodes } from '../api/apis/Shows';
import { Playback_stopped } from '../api/apis/Playback';
import { Userdata_played } from '../api/apis/Userdata';
import { userId } from '../lib/api';
import { router } from '../lib/inertia';
import { bandwidth, measured } from '../player/bitrate';
import { maxBitrate } from '../player/prefs';

// How long a launch waits for the bandwidth test; the app's player then starts on the default cap.
const MEASURE_WAIT = 6000;
// The cap the app's player used before it took the user's choice and the measured bandwidth.
const NO_CAP = 120e6;

// Imported by the components that show play links: the click hands the player its tracks and queue.

export type Tracks = { audioStreamIndex?: number; subtitleStreamIndex?: number; mediaSourceId?: string };
const TRACKS = 'larafin_tracks';
const QUEUE = 'larafin_queue';

/** The item after `id` in the queue "Play all" started, if `id` is in it. */
export const queuedAfter = (id: string): string | null => {
    const queue = JSON.parse(sessionStorage.getItem(QUEUE) ?? '[]') as string[];
    // The player's item id is hyphenated, the API's are not.
    const at = queue.indexOf(id.replace(/-/g, ''));
    return at < 0 ? null : (queue[at + 1] ?? null);
};
/** The item before `id` in that queue. */
export const queuedBefore = (id: string): string | null => {
    const queue = JSON.parse(sessionStorage.getItem(QUEUE) ?? '[]') as string[];
    const at = queue.indexOf(id.replace(/-/g, ''));
    return at > 0 ? queue[at - 1] : null;
};
const INTROS = 'larafin_intros';
const introKey = (id: string) => `${INTROS}_${id.replace(/-/g, '')}`;
/** The intros play before `id`: they and `id` lead the queue, and their pages are marked so none asks again. */
export const playIntros = (intros: string[], id: string) => {
    const plain = id.replace(/-/g, '');
    const queue = JSON.parse(sessionStorage.getItem(QUEUE) ?? '[]') as string[];
    sessionStorage.setItem(QUEUE, JSON.stringify([...intros, ...(queue.includes(plain) ? queue : [plain])]));
    // The first intro is opened by a visit, not by go(): no carry marks it, so its page needs the mark too.
    [...intros, plain].forEach((i) => sessionStorage.setItem(introKey(i), '1'));
    void router.visit(`/web/items/${intros[0]}/play`, { replace: true });
};
/** Whether the intros of `id` were played before it, read once. */
export const takeIntros = (id: string): boolean => {
    const done = sessionStorage.getItem(introKey(id)) !== null;
    sessionStorage.removeItem(introKey(id));
    return done;
};
// The item page's pickers; the empty "none" subtitle option is -1, as in jellyfin-web.
const picked = (id: string, name: string) => {
    const value = document.querySelector<HTMLSelectElement>(`select[name=${name}][data-item="${id}"]`)?.value;
    return value === undefined ? undefined : value === '' ? -1 : Number(value);
};

type Stream = {
    Index?: number | null;
    Type?: string | null;
    Codec?: string | null;
    DisplayTitle?: string | null;
    Language?: string | null;
};
type Carry = { to: string; streams: Stream[]; audio: number | null; subtitle: number };
const CARRY = 'larafin_carry';

/** Before the next or previous item plays: the tracks playing now, for it to match, as jellyfin-web's autoSetNextTracks. */
export const carryTracks = (to: string, streams: Stream[], audio: number | null, subtitle: number) =>
    sessionStorage.setItem(CARRY, JSON.stringify({ to: to.replace(/-/g, ''), streams, audio, subtitle }));

/** The tracks carried to `id`, read once. */
export const takeCarry = (id: string): Carry | null => {
    const saved = JSON.parse(sessionStorage.getItem(CARRY) ?? 'null') as Carry | null;
    sessionStorage.removeItem(CARRY);
    return saved?.to === id.replace(/-/g, '') ? saved : null;
};

// jellyfin-web's rankStreamType: same codec and same place 1 each, same title and language 2 each, 3 at least; "none" stays none.
export const rankStream = (
    prev: Stream[],
    at: number | null,
    next: Stream[],
    type: 'Audio' | 'Subtitle',
): number | null | undefined => {
    if (at === -1) return type === 'Subtitle' ? -1 : undefined;
    const was = prev.find((s) => s.Index === at);
    if (!was) return undefined;
    const place = prev.filter((s) => s.Type === type).indexOf(was);
    let best: number | null | undefined;
    let top = 0;
    next.filter((s) => s.Type === type).forEach((s, i) => {
        const score =
            Number(was.Codec === s.Codec) +
            Number(place === i) +
            (was.DisplayTitle && was.DisplayTitle === s.DisplayTitle ? 2 : 0) +
            (was.Language && was.Language !== 'und' && was.Language === s.Language ? 2 : 0);
        if (score > top && score >= 3) [top, best] = [score, s.Index];
    });
    return best;
};

/** The tracks picked on the item page before opening the player, read once. */
export const pickedTracks = (id: string): Tracks | null => {
    const saved = JSON.parse(sessionStorage.getItem(TRACKS) ?? 'null') as (Tracks & { id: string }) | null;
    sessionStorage.removeItem(TRACKS);
    return saved?.id === id ? saved : null;
};

// The app plays video in ExoPlayer, as jellyfin-web's ExoPlayerPlugin does: its WebView refuses play() a few seconds after the click.
const onPlayLink = (e: MouseEvent) => {
    const link = e.target instanceof Element ? e.target.closest<HTMLAnchorElement>('a[href*="/play"]') : null;
    if (!link?.pathname.endsWith('/play')) return;
    // photos and books open in the WebView, not in ExoPlayer
    if (link.dataset.media === 'Photo' || link.dataset.media === 'Book') return;
    const id = link.pathname.split('/').at(-2) ?? '';
    const tracks: Tracks = {
        audioStreamIndex: picked(id, 'AudioStreamIndex'),
        subtitleStreamIndex: picked(id, 'SubtitleStreamIndex'),
    };
    // another version picked on the item page plays in its place, as Jellyfin's mediaSourceId
    const version = document.querySelector<HTMLSelectElement>(`select[name=MediaSourceId][data-item="${id}"]`)?.value;
    const other = version && version.replace(/-/g, '') !== id.replace(/-/g, '') ? version : undefined;
    if (other) tracks.mediaSourceId = other;
    if (version !== undefined) link.search = other ? `?source=${other}` : '';
    sessionStorage.setItem(TRACKS, JSON.stringify({ id, ...tracks }));
    // a new play starts afresh: intros left unfinished before do not skip this one's
    Object.keys(sessionStorage).filter((k) => k.startsWith(`${INTROS}_`)).forEach((k) => sessionStorage.removeItem(k));
    const queue = link.dataset.queue?.split(',') ?? [];
    if (queue.length) sessionStorage.setItem(QUEUE, JSON.stringify(queue));
    else sessionStorage.removeItem(QUEUE);
    // Like Jellyfin's "play all": the whole query, up to 300 items; the page shown stands in until it answers.
    const query = link.dataset.queueQuery;
    const whole = query
        ? Items_indexUsersByUserId({ path: { userId: userId() }, query: JSON.parse(query) }).then(
              (r) => (sessionStorage.setItem(QUEUE, JSON.stringify(r.Items.map((i) => i.Id))), r.Items.map((i) => i.Id)),
              () => queue,
          )
        : Promise.resolve(queue);
    // A controlled session, when one is selected, takes the click: playback starts there and the page stays.
    const detail: PlayRequest = { ids: whole.then((ids) => (ids.length ? ids : [id])), ticks: Number(link.dataset.ticks ?? 0), tracks };
    if (!dispatchEvent(new CustomEvent('larafin:play', { cancelable: true, detail }))) {
        e.preventDefault();
        e.stopPropagation();
        return;
    }
    if (!window.NativePlayer?.isEnabled() && !window.ExternalPlayer?.isEnabled()) return;
    e.preventDefault();
    e.stopPropagation();
    void whole.then(async (ids) => {
        // As jellyfin-web for a lone episode: the whole series, started at it, so ExoPlayer's next and previous work.
        if (!ids.length) ids = await seriesQueue(id);
        const at = ids.indexOf(id.replace(/-/g, ''));
        nativePlay(ids.length ? ids : [id], Number(link.dataset.ticks ?? 0), tracks, Math.max(at, 0));
    });
};

/** The episodes of `id`'s series, if `id` is an episode. */
const seriesQueue = async (id: string): Promise<string[]> => {
    const item = await Items_showForUser({ path: { userId: userId(), itemId: id } }).catch(() => null);
    if (item?.Type !== 'Episode' || !item.SeriesId) return [];
    const list = await Shows_episodes({ path: { seriesId: item.SeriesId }, query: { fields: 'Id' } }).catch(() => null);
    return list?.Items.map((i) => i.Id) ?? [];
};

// The bandwidth the launch goes by: the measured one, or the test's answer within the wait (undefined when it is slower).
const launchBandwidth = (): Promise<number | undefined> => {
    const known = bandwidth();
    if (known !== undefined) return Promise.resolve(known);
    return new Promise((resolve) => {
        const timer = setTimeout(() => resolve(undefined), MEASURE_WAIT);
        void measured().then((value) => {
            clearTimeout(timer);
            resolve(value);
        });
    });
};

/** Every video launch goes through here: the app's ExoPlayer takes it when the app enables it, true then. */
export const nativePlay = (ids: string[], startPositionTicks = 0, tracks: Tracks = {}, startIndex = 0): boolean => {
    // the app's external player (VLC, MX Player…) wins, as in jellyfin-web where its plugin comes first
    if (window.ExternalPlayer?.isEnabled()) {
        external = { id: ids[startIndex], ms: startPositionTicks / 1e4 };
        window.ExternalPlayer.initPlayer(JSON.stringify({ ids: [ids[startIndex]], startPositionTicks, ...tracks }));
        return true;
    }
    const player = window.NativePlayer;
    if (!player?.isEnabled()) return false;
    // The app picks the cap by where the server is: the user's choice on a LAN, else the same limit as the web player.
    void launchBandwidth().then((bps) => {
        const choice = maxBitrate();
        const remote = Math.round(Math.min(choice > 0 ? choice : Infinity, bps ?? Infinity));
        player.loadPlayer(
            JSON.stringify({ ids, startIndex, startPositionTicks, ...tracks }),
            JSON.stringify({
                maxStreamingBitrateLocal: choice > 0 ? choice : NO_CAP,
                maxStreamingBitrateRemote: Number.isFinite(remote) ? remote : NO_CAP,
            }),
        );
    });
    return true;
};

// The app calls these back when the external player returns, as jellyfin-web's ExternalPlayerPlugin.
let external: { id: string; ms?: number } | undefined;
const report = (played: boolean) => {
    const done = external;
    external = undefined;
    if (!done) return;
    // no position from the player means it ran to the end, as jellyfin-web takes the duration then
    const sent = played || !done.ms ? Userdata_played({ path: { itemId: done.id } }) : Playback_stopped({ body: { ItemId: done.id, PositionTicks: Math.round(done.ms * 1e4) } });
    void sent.finally(() => router.visit(location.pathname + location.search));
};
window.ExtPlayer = {
    notifyTimeUpdate: (ms?: number) => {
        if (external) external.ms = ms;
    },
    notifyEnded: () => report(false),
    notifyCanceled: () => {
        if (external && !external.ms) external = undefined;
        report(false);
    },
};

export type PlayRequest = { ids: Promise<string[]>; ticks: number; tracks: Tracks };
document.addEventListener('click', onPlayLink, true);
