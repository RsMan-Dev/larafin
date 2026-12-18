import { createMemo, createResource, For } from 'solid-js';
import { Browse_albumArtists, Browse_artists, Browse_genres, Browse_studios } from '../../../api/apis/Browse';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { Latest_latestUsersByUserId, Latest_resumeUsersByUserIdItems } from '../../../api/apis/Latest';
import { Shows_upcoming } from '../../../api/apis/Shows';
import type { View, ItemsIndexUsersByUserIdData } from '../../../api/types.gen';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { isItem, type Entry } from '../../../lib/items';
import Grid from '../../atoms/Grid';
import Row from '../../molecules/Row';
import { fail, list } from './state';
import type { Family } from '../../../lib/shapes';
import { date, t } from '../../../lib/i18n';

type Props = { view: View };
type Query = NonNullable<ItemsIndexUsersByUserIdData['query']>;

const rowFamily = (view: View): Family => (view.CollectionType === 'music' ? 'wide' : 'tall');

export function Suggestions(props: Props) {
    const [resume] = createResource(() =>
        list(Latest_resumeUsersByUserIdItems({ path: { userId: userId() }, query: { parentId: props.view.Id, limit: 12, fields: FIELDS, ...IMAGE_QUERY } })),
    );
    const [latest] = createResource(() =>
        Latest_latestUsersByUserId({ path: { userId: userId() }, query: { parentId: props.view.Id, limit: 16, fields: FIELDS, ...IMAGE_QUERY } }).catch((e) => (fail(e), [])),
    );

    return (
        <>
            <Row title={t('library.sections.resume')} items={resume() ?? []} family="wide" />
            <Row title={t('library.sections.latest')} items={latest() ?? []} family={rowFamily(props.view)} />
        </>
    );
}

/** One shelf of the library's items for a genre, titled with a link to the genre. */
function GenreRow(props: Props & { genre: Entry; types?: string }) {
    const [items] = createResource(() =>
        list(
            Items_indexUsersByUserId({
                path: { userId: userId() },
                query: {
                    parentId: props.view.Id,
                    recursive: true,
                    includeItemTypes: props.types,
                    genres: props.genre.Name,
                    sortBy: 'SortName',
                    limit: 12,
                    fields: FIELDS,
                    ...IMAGE_QUERY,
                },
            }),
        ),
    );

    return <Row title={props.genre.Name} href={`/web/items/${props.genre.Id}`} items={items() ?? []} family={rowFamily(props.view)} />;
}

export function Genres(props: Props & { types?: string }) {
    const [genres] = createResource(() => list(Browse_genres({ query: { parentId: props.view.Id } })));

    return <For each={genres() ?? []}>{(genre) => <GenreRow view={props.view} types={props.types} genre={genre} />}</For>;
}

export function Studios(props: Props) {
    const [studios] = createResource(() => list(Browse_studios({ query: { parentId: props.view.Id } })));

    return <Grid items={studios() ?? []} shape="backdrop" />;
}

export function Artists(props: Props & { album?: boolean }) {
    const [artists] = createResource(() =>
        list((props.album ? Browse_albumArtists : Browse_artists)({ query: { parentId: props.view.Id, fields: FIELDS, ...IMAGE_QUERY } })),
    );

    return <Grid items={artists() ?? []} shape="square" />;
}

/** « Aujourd'hui », « Demain », then « Lundi 8 déc. ». */
function dayLabel(key: string) {
    if (!key) return t('library.sections.unknownDate');
    const day = new Date(`${key}T00:00:00`);
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    const diff = Math.round((day.getTime() - today.getTime()) / 864e5);
    if (diff === 0) return t('library.sections.today');
    if (diff === 1) return t('library.sections.tomorrow');
    const text = date(day, { weekday: 'long', day: 'numeric', month: 'short' });
    return text[0].toUpperCase() + text.slice(1);
}

export function Upcoming(props: Props) {
    const [items] = createResource(() => list(Shows_upcoming({ query: { parentId: props.view.Id, fields: FIELDS, ...IMAGE_QUERY } })));
    const days = createMemo(() => {
        const groups = new Map<string, Entry[]>();
        for (const item of items() ?? []) {
            const date = isItem(item) ? item.PremiereDate : null;
            const key = date ? new Date(date).toLocaleDateString('en-CA') : '';
            groups.set(key, [...(groups.get(key) ?? []), item]);
        }
        return [...groups];
    });

    return (
        <For each={days()}>
            {([key, group]) => (
                <section class="mb-10">
                    <h2 class="mb-3 text-2xl font-semibold">{dayLabel(key)}</h2>
                    <Grid items={group} shape="backdrop" />
                </section>
            )}
        </For>
    );
}

export function Playlists() {
    const [lists] = createResource(() =>
        list(
            Items_indexUsersByUserId({
                path: { userId: userId() },
                query: { includeItemTypes: 'Playlist', recursive: true, mediaTypes: 'Audio', sortBy: 'SortName', fields: FIELDS, ...IMAGE_QUERY },
            }),
        ),
    );

    return <Grid items={lists() ?? []} shape="square" />;
}

/** One music shelf: items (or artists) matching a query. */
function MusicRow(props: Props & { title: string; artists?: boolean; query: Query }) {
    const [items] = createResource(() => {
        const query = { parentId: props.view.Id, recursive: true, limit: 16, fields: FIELDS, ...IMAGE_QUERY, ...props.query };
        return list(props.artists ? Browse_artists({ query }) : Items_indexUsersByUserId({ path: { userId: userId() }, query }));
    });

    return <Row title={props.title} items={items() ?? []} family="wide" />;
}

export function MusicSuggestions(props: Props) {
    const played: Query = { filters: 'IsPlayed', includeItemTypes: 'Audio' };
    const favorite: Query = { filters: 'IsFavorite', sortBy: 'SortName' };
    return (
        <>
            <Suggestions view={props.view} />
            <MusicRow view={props.view} title={t('library.sections.recentlyPlayed')} query={{ ...played, sortBy: 'DatePlayed', sortOrder: 'Descending' }} />
            <MusicRow view={props.view} title={t('library.sections.mostPlayed')} query={{ ...played, sortBy: 'PlayCount', sortOrder: 'Descending' }} />
            <MusicRow view={props.view} title={t('library.sections.favoriteAlbums')} query={{ ...favorite, includeItemTypes: 'MusicAlbum' }} />
            <MusicRow view={props.view} title={t('library.sections.favoriteArtists')} artists query={favorite} />
            <MusicRow view={props.view} title={t('library.sections.favoriteSongs')} query={{ ...favorite, includeItemTypes: 'Audio' }} />
        </>
    );
}
