import { router } from '../../../lib/inertia';
import { userId } from '../../../lib/api';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { Music_byId, Music_byIdAlbums, Music_byIdArtists } from '../../../api/apis/Music';
import { isItem, type Entry } from '../../../lib/items';
import { player } from '../../../player/controller';

// Same session keys as platform/native.ts and Reader/slides.ts: the player pages read them when they open.
const QUEUE = 'larafin_queue';
const TRACKS = 'larafin_tracks';
const SLIDESHOW = 'larafin_slideshow';

/** Plays the ids in order: songs in the now-playing bar, videos on the player page with the rest queued. */
export function playIds(ids: string[]) {
    if (ids.length) void player.play(ids);
}

/** Opens the slideshow on the first photo; `auto` starts the timed advance. */
export function playPhotos(ids: string[], auto = true) {
    if (!ids.length) return;
    sessionStorage.setItem(QUEUE, JSON.stringify(ids));
    sessionStorage.setItem(SLIDESHOW, auto ? 'auto' : '');
    router.visit(`/web/items/${ids[0]}/slideshow`);
}

/** Photo ids directly under the parent, as the photo album lists them. */
const photoIds = async (query: { parentId: string; sortBy?: string }) =>
    (await Items_indexUsersByUserId({ path: { userId: userId() }, query: { includeItemTypes: 'Photo', limit: 1000, ...query } })).Items.map((i) => i.Id);

/** The version picked on the item page: each version is its own item, the player plays the picked one. */
const versionOf = (id: string) =>
    document.querySelector<HTMLSelectElement>(`select[name=MediaSourceId][data-item="${id}"]`)?.value || id;

/** The player URL of the picked version, from the start when asked. */
export function playHref(id: string, fromStart = false): string {
    return `/web/items/${versionOf(id)}/play${fromStart ? '?start=0' : ''}`;
}

/** Remembers the version, audio and subtitle tracks picked on the item page before the player opens. */
export function rememberPicks(id: string) {
    const pick = (name: string) => document.querySelector<HTMLSelectElement>(`select[name=${name}][data-item="${id}"]`)?.value; // i18n-ignore
    const sub = pick('SubtitleStreamIndex');
    const audio = pick('AudioStreamIndex');
    sessionStorage.setItem(
        TRACKS,
        JSON.stringify({
            // the player reads the tracks only for the item it opens, i.e. the picked version
            id: versionOf(id),
            mediaSourceId: pick('MediaSourceId'),
            audioStreamIndex: audio === undefined ? undefined : Number(audio),
            subtitleStreamIndex: sub === undefined ? undefined : sub === '' ? -1 : Number(sub),
        }),
    );
}

/** Every playable descendant of a folder, artist or genre (or the item itself), in `sortBy` order. */
export async function descendantIds(item: Entry, sortBy: string): Promise<string[]> {
    const media = item.Type === 'MusicArtist' || item.Type === 'MusicGenre' ? 'Audio' : 'Audio,Movie,Episode,Video';
    const scope =
        item.Type === 'MusicArtist' ? { artistIds: item.Id } : item.Type === 'MusicGenre' || item.Type === 'Genre' ? { GenreIds: item.Id } : { parentId: item.Id };
    const found = await Items_indexUsersByUserId({ path: { userId: userId() }, query: { recursive: true, includeItemTypes: media, limit: 300, sortBy, ...scope } });
    return found.Items.map((i) => i.Id);
}

/** "Mélanger": every playable descendant (or the item itself), in random order. */
export async function shuffle(item: Entry) {
    if (item.Type === 'PhotoAlbum') return playPhotos(await photoIds({ parentId: item.Id, sortBy: 'Random' }), true);
    playIds(await descendantIds(item, 'Random'));
}

/** "Lire" on a photo or photo album opens the slideshow; `shuffle` starts its timed advance. */
export async function playItem(item: Entry, opts?: { shuffle?: boolean }) {
    const auto = !!opts?.shuffle;
    if (item.MediaType === 'Photo') {
        const parentId = isItem(item) ? item.ParentId : null;
        if (!parentId) return playPhotos([item.Id], auto);
        const ids = await photoIds({ parentId, sortBy: 'SortName' });
        const at = Math.max(0, ids.indexOf(item.Id));
        // shortcut: the queue is rotated to start on the picked photo, so the ones before it come last
        return playPhotos([...ids.slice(at), ...ids.slice(0, at)], auto);
    }
    if (item.Type === 'PhotoAlbum') return playPhotos(await photoIds({ parentId: item.Id, sortBy: 'SortName' }), auto);
    if (item.Type === 'Book') return router.visit(`/web/items/${item.Id}/read`);
    playIds([item.Id]);
}

/** "Mix instantané": the server's mix built from the item. */
export async function instantMix(item: Entry) {
    const path = { itemId: item.Id };
    const query = { userId: userId(), limit: 100 };
    const found = await (item.Type === 'MusicAlbum'
        ? Music_byIdAlbums({ path, query })
        : item.Type === 'MusicArtist'
          ? Music_byIdArtists({ path, query })
          : Music_byId({ path, query }));
    playIds(found.Items.map((i) => i.Id));
}
