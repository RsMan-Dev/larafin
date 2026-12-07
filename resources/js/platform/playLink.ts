import { Items_indexUsersByUserId } from '../api/apis/Items';
import { userId } from '../lib/api';

// Imported by the components that show play links: the click hands the player its tracks and queue.

export type Tracks = { audioStreamIndex?: number; subtitleStreamIndex?: number };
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
// The item page's pickers; the empty "none" subtitle option is -1, as in jellyfin-web.
const picked = (id: string, name: string) => {
    const value = document.querySelector<HTMLSelectElement>(`select[name=${name}][data-item="${id}"]`)?.value;
    return value === undefined ? undefined : value === '' ? -1 : Number(value);
};

/** The tracks picked on the item page before opening the player, read once. */
export const pickedTracks = (id: string): Tracks | null => {
    const saved = JSON.parse(sessionStorage.getItem(TRACKS) ?? 'null') as (Tracks & { id: string }) | null;
    sessionStorage.removeItem(TRACKS);
    return saved?.id === id ? saved : null;
};

// The app plays video in ExoPlayer, as jellyfin-web's ExoPlayerPlugin does: its WebView refuses play() a few seconds after the click.
const onPlayLink = (e: MouseEvent) => {
    const link = e.target instanceof Element ? e.target.closest<HTMLAnchorElement>('a[href$="/play"]') : null;
    if (!link) return;
    // photos and books open in the WebView, not in ExoPlayer
    if (link.dataset.media === 'Photo' || link.dataset.media === 'Book') return;
    const id = link.pathname.split('/').at(-2) ?? '';
    const tracks = {
        audioStreamIndex: picked(id, 'AudioStreamIndex'),
        subtitleStreamIndex: picked(id, 'SubtitleStreamIndex'),
    };
    sessionStorage.setItem(TRACKS, JSON.stringify({ id, ...tracks }));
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
    if (!window.NativePlayer?.isEnabled()) return;
    e.preventDefault();
    e.stopPropagation();
    void whole.then((ids) => nativePlay(ids.length ? ids : [id], Number(link.dataset.ticks ?? 0), tracks));
};

/** Every video launch goes through here: the app's ExoPlayer takes it when the app enables it, true then. */
export const nativePlay = (ids: string[], startPositionTicks = 0, tracks: Tracks = {}): boolean => {
    if (!window.NativePlayer?.isEnabled()) return false;
    window.NativePlayer.loadPlayer(
        JSON.stringify({ ids, startPositionTicks, ...tracks }),
        JSON.stringify({ maxStreamingBitrateLocal: 120e6, maxStreamingBitrateRemote: 120e6 }),
    );
    return true;
};

export type PlayRequest = { ids: Promise<string[]>; ticks: number; tracks: Tracks };
document.addEventListener('click', onPlayLink, true);
