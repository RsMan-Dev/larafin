import { createSignal } from 'solid-js';
import { router } from '../../../lib/inertia';
import { api } from '../../../lib/api';
import type { ItemsResult } from '../../../types';

export const PAGE_SIZE = 100;

export type Query = Record<string, string | number | boolean | undefined>;

export const SORTS: [string, string][] = [
    ['SortName', 'Nom'],
    ['CommunityRating', 'Note de la communauté'],
    ['CriticRating', 'Note des critiques'],
    ['DateCreated', "Date d'ajout"],
    ['DatePlayed', 'Date de lecture'],
    ['OfficialRating', 'Classification parentale'],
    ['PlayCount', 'Nombre de lectures'],
    ['PremiereDate', 'Date de sortie'],
    ['Runtime', 'Durée'],
];

/** Sorts that only make sense for audio and episodes, appended to SORTS. */
export const AUDIO_SORTS: [string, string][] = [['Album', 'Album'], ['AlbumArtist', "Artiste de l'album"], ['Artist', 'Artiste'], ...SORTS];
export const EPISODE_SORTS: [string, string][] = [['SeriesSortName,ParentIndexNumber,IndexNumber', 'Série'], ...SORTS];

export const FLAGS: [string, string][] = [
    ['IsUnplayed', 'Non vus'],
    ['IsPlayed', 'Vus'],
    ['IsResumable', 'Reprendre'],
    ['IsFavorite', 'Favoris'],
];

/** Tabs per CollectionType, as [key, label]; the key is the `tab` query value. */
export const TABS: Record<string, [string, string][]> = {
    movies: [
        ['main', 'Films'],
        ['suggestions', 'Suggestions'],
        ['favorites', 'Favoris'],
        ['collections', 'Collections'],
        ['genres', 'Genres'],
    ],
    tvshows: [
        ['main', 'Séries'],
        ['suggestions', 'Suggestions'],
        ['upcoming', 'À venir'],
        ['favorites', 'Favoris'],
        ['genres', 'Genres'],
        ['studios', 'Réseaux'],
        ['episodes', 'Épisodes'],
    ],
    music: [
        ['main', 'Albums'],
        ['suggestions', 'Suggestions'],
        ['albumartists', "Artistes d'album"],
        ['artists', 'Artistes'],
        ['playlists', 'Playlists'],
        ['songs', 'Morceaux'],
        ['genres', 'Genres'],
    ],
    homevideos: [['main', 'Vidéos et photos']],
    boxsets: [['main', 'Collections']],
};
export const DEFAULT_TABS: [string, string][] = [['main', 'Dossiers']];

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

const EMPTY: ItemsResult = { Items: [], TotalRecordCount: 0 };

export const fetchItems = (path: string, query: Query) =>
    api<ItemsResult>(path, { query }).catch((e) => {
        fail(e);
        return EMPTY;
    });

export const list = (path: string, query: Query) => fetchItems(path, query).then((r) => r.Items);

/** Changes the query string through Inertia (keeps history and back button); null removes a key. */
export function go(patch: Record<string, string | null>) {
    const next = new URLSearchParams(location.search);
    for (const [key, value] of Object.entries(patch)) {
        if (value) next.set(key, value);
        else next.delete(key);
    }
    router.visit(`${location.pathname}?${next}`, { preserveState: true, preserveScroll: true });
}
