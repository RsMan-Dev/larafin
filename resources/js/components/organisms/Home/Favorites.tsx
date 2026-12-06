import { createResource, For, Show } from 'solid-js';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { listItems } from '../../../lib/items';
import { Shelf } from './Shelf';

const GROUPS = [
    ['Films', 'Movie', 'portrait'],
    ['Séries', 'Series', 'portrait'],
    ['Épisodes', 'Episode', 'backdrop'],
    ['Collections', 'BoxSet', 'portrait'],
    ['Artistes', 'MusicArtist', 'square'],
    ['Albums', 'MusicAlbum', 'square'],
] as const;

export default function Favorites() {
    const rows = GROUPS.map(([title, type, shape]) => ({
        title,
        shape,
        res: createResource(() =>
            listItems(`/Users/${userId()}/Items`, {
                Filters: 'IsFavorite',
                Recursive: true,
                IncludeItemTypes: type,
                SortBy: 'SortName',
                Fields: FIELDS,
                ...IMAGE_QUERY,
            }),
        )[0],
    }));
    const [persons] = createResource(() => listItems('/Persons', { userId: userId(), IsFavorite: true }));
    const empty = () => [...rows.map((r) => r.res), persons].every((r) => !r.loading && !r()?.length);

    return (
        <>
            <For each={rows}>{(r) => <Shelf title={r.title} shape={r.shape} res={r.res} />}</For>
            <Shelf title="Personnes" shape="portrait" res={persons} />
            <Show when={empty()}>
                <p class="empty">Aucun favori</p>
            </Show>
        </>
    );
}
