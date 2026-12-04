import { createResource, For } from 'solid-js';
import { Link } from 'inertia-adapter-solid';
import { api, formatRuntime, FIELDS, IMAGE_QUERY, userId } from '../../api';
import type { ItemsResult } from '../../types';
import Shelf from './Shelf';

const PAGE = { Limit: 100, SortBy: 'SortName', Fields: FIELDS, ...IMAGE_QUERY };

/** Films, then series, that carry a person, genre or studio. */
export function Related(props: { id: string; by: 'PersonIds' | 'GenreIds' | 'StudioIds' }) {
    const query = (type: string) => ({ ...PAGE, [props.by]: props.id, Recursive: true, IncludeItemTypes: type });

    return (
        <>
            <Shelf title="Films" grid path={`/Users/${userId()}/Items`} query={query('Movie')} />
            <Shelf title="Séries" grid path={`/Users/${userId()}/Items`} query={query('Series')} />
        </>
    );
}

/** The children of a box set. */
export function Children(props: { id: string }) {
    return <Shelf title="Éléments" grid path={`/Users/${userId()}/Items`} query={{ ...PAGE, ParentId: props.id }} />;
}

/** The albums of a music artist. */
export function Albums(props: { id: string }) {
    const query = { ...PAGE, ArtistIds: props.id, Recursive: true, IncludeItemTypes: 'MusicAlbum' };
    return <Shelf title="Albums" grid shape="square" path={`/Users/${userId()}/Items`} query={query} />;
}

/** The tracks of an album, numbered, with their runtime. */
export function Tracks(props: { id: string }) {
    const [tracks] = createResource(() =>
        api<ItemsResult>(`/Users/${userId()}/Items`, { query: { ParentId: props.id, SortBy: 'IndexNumber', Limit: 100 } }).then(
            (r) => r.Items,
            () => [],
        ),
    );

    return (
        <section class="mb-10">
            <h2 class="mb-3 text-[1.4rem] font-semibold">Pistes</h2>
            <ol class="divide-y divide-line">
                <For each={tracks()}>
                    {(t) => (
                        <li>
                            <Link href={`/web/items/${t.Id}`} class="focusable flex justify-between space-x-4 px-3 py-2" data-nav>
                                <span>
                                    {t.IndexNumber}. {t.Name}
                                </span>
                                <span class="text-muted">{formatRuntime(t.RunTimeTicks)}</span>
                            </Link>
                        </li>
                    )}
                </For>
            </ol>
        </section>
    );
}
