import { createSignal } from 'solid-js';
import { router } from '../../../lib/inertia';
import type { ItemPage, Listing } from '../../../api/types.gen';

export const PAGE_SIZE = 100;

export const SORTS: [string, string][] = [
    ['SortName', 'library.sort.name'],
    ['CommunityRating', 'library.sort.communityRating'],
    ['CriticRating', 'library.sort.criticRating'],
    ['DateCreated', 'library.sort.dateAdded'],
    ['DatePlayed', 'library.sort.datePlayed'],
    ['OfficialRating', 'library.sort.officialRating'],
    ['PlayCount', 'library.sort.playCount'],
    ['PremiereDate', 'library.sort.premiereDate'],
    ['Runtime', 'library.sort.runtime'],
];

/** Sorts that only make sense for audio and episodes, appended to SORTS. Labels are translation keys. */
export const AUDIO_SORTS: [string, string][] = [['Album', 'library.sort.album'], ['AlbumArtist', 'library.sort.albumArtist'], ['Artist', 'library.sort.artist'], ...SORTS];
export const EPISODE_SORTS: [string, string][] = [['SeriesSortName,ParentIndexNumber,IndexNumber', 'library.sort.series'], ...SORTS];

export const FLAGS: [string, string][] = [
    ['IsUnplayed', 'library.filters.unplayed'],
    ['IsPlayed', 'library.filters.played'],
    ['IsResumable', 'library.filters.resumable'],
    ['IsFavorite', 'library.filters.favorites'],
];

/** Tabs per CollectionType, as [key, label]; the key is the `tab` query value and the label a translation key. */
export const TABS: Record<string, [string, string][]> = {
    movies: [
        ['main', 'library.tabs.movies'],
        ['suggestions', 'library.tabs.suggestions'],
        ['favorites', 'library.tabs.favorites'],
        ['collections', 'library.tabs.collections'],
        ['genres', 'library.tabs.genres'],
    ],
    tvshows: [
        ['main', 'library.tabs.series'],
        ['suggestions', 'library.tabs.suggestions'],
        ['upcoming', 'library.tabs.upcoming'],
        ['favorites', 'library.tabs.favorites'],
        ['genres', 'library.tabs.genres'],
        ['studios', 'library.tabs.networks'],
        ['episodes', 'library.tabs.episodes'],
    ],
    music: [
        ['main', 'library.tabs.albums'],
        ['suggestions', 'library.tabs.suggestions'],
        ['albumartists', 'library.tabs.albumArtists'],
        ['artists', 'library.tabs.artists'],
        ['playlists', 'library.tabs.playlists'],
        ['songs', 'library.tabs.songs'],
        ['genres', 'library.tabs.genres'],
    ],
    homevideos: [['main', 'library.tabs.homeVideos']],
    boxsets: [['main', 'library.tabs.collections']],
};
export const DEFAULT_TABS: [string, string][] = [['main', 'library.tabs.folders']];

/** The item type of the main grid, per CollectionType. */
export const ITEM_TYPE: Record<string, string> = {
    movies: 'Movie',
    tvshows: 'Series',
    music: 'MusicAlbum',
    boxsets: 'BoxSet',
};

const [error, setError] = createSignal('');
export { error };

/** Shows a failed request in the page banner instead of swallowing it. */
export const fail = (e: unknown) => setError(e instanceof Error ? e.message : String(e));

const EMPTY: ItemPage = { Items: [], TotalRecordCount: 0, StartIndex: 0 };

export const fetchItems = (call: Promise<Listing>) =>
    call.catch((e) => {
        fail(e);
        return EMPTY;
    });

export const list = (call: Promise<Listing>) => fetchItems(call).then((r) => r.Items);

/** Changes the query string through Inertia (keeps history and back button); null removes a key. */
export function go(patch: Record<string, string | null>) {
    const next = new URLSearchParams(location.search);
    for (const [key, value] of Object.entries(patch)) {
        if (value) next.set(key, value);
        else next.delete(key);
    }
    router.visit(`${location.pathname}?${next}`, { preserveState: true, preserveScroll: true });
}
