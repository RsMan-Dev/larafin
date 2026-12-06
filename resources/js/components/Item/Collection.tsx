import { For } from 'solid-js';
import { FIELDS, IMAGE_QUERY, userId } from '../../api';
import Shelf from './Shelf';

const PAGE = { Limit: 100, SortBy: 'SortName', Fields: FIELDS, ...IMAGE_QUERY };

/** What carries a person, genre or studio, one grid per type as the reference groups them. */
export function Related(props: { id: string; by: 'PersonIds' | 'GenreIds' | 'StudioIds' }) {
    const query = (type: string) => ({ ...PAGE, [props.by]: props.id, Recursive: true, IncludeItemTypes: type });
    const path = `/Users/${userId()}/Items`;

    return (
        <For each={GROUPS.filter(([, type]) => type !== 'BoxSet')}>
            {([title, type]) => <Shelf title={title} grid shape={type === 'MusicAlbum' ? 'square' : undefined} path={path} query={query(type)} />}
        </For>
    );
}

const GROUPS: [string, string][] = [
    ['Films', 'Movie'],
    ['Séries', 'Series'],
    ['Épisodes', 'Episode'],
    ['Albums', 'MusicAlbum'],
    ['Livres', 'Book'],
    ['Collections', 'BoxSet'],
];

/** The children of a box set, one grid per type as the reference groups them. */
export function Children(props: { id: string }) {
    const query = (type: string) => ({ ...PAGE, ParentId: props.id, IncludeItemTypes: type });
    const path = `/Users/${userId()}/Items`;

    return (
        <>
            <For each={GROUPS}>{([title, type]) => <Shelf title={title} grid shape={type === 'MusicAlbum' ? 'square' : undefined} path={path} query={query(type)} />}</For>
            <Shelf title="Vidéos" grid path={path} query={{ ...PAGE, ParentId: props.id, MediaTypes: 'Video', ExcludeItemTypes: 'Movie,Episode' }} />
        </>
    );
}

/** The albums of a music artist. */
export function Albums(props: { id: string }) {
    const query = { ...PAGE, ArtistIds: props.id, Recursive: true, IncludeItemTypes: 'MusicAlbum' };
    return <Shelf title="Albums" grid shape="square" path={`/Users/${userId()}/Items`} query={query} />;
}
