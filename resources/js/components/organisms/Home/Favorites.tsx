import { createSignal, For, Show } from 'solid-js';
import { Browse_persons } from '../../../api/apis/Browse';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import type { Entry } from '../../../lib/items';
import { Shelf, shelfItems } from './Shelf';

const GROUPS = [
    ['Films', 'Movie', 'portrait'],
    ['Séries', 'Series', 'portrait'],
    ['Épisodes', 'Episode', 'backdrop'],
    ['Collections', 'BoxSet', 'portrait'],
    ['Artistes', 'MusicArtist', 'square'],
    ['Albums', 'MusicAlbum', 'square'],
] as const;

/** The favourite items by type, then people; one message once every row came back empty. */
export default function Favorites() {
    const [empties, setEmpties] = createSignal(0);
    const count = (items: Entry[]) => (items.length || setEmpties((n) => n + 1), items);
    const favorites = (type: string) => () =>
        shelfItems(
            Items_indexUsersByUserId({ path: { userId: userId() }, query: { filters: 'IsFavorite', recursive: true, includeItemTypes: type, sortBy: 'SortName', fields: FIELDS, ...IMAGE_QUERY } }),
        ).then(count);

    return (
        <>
            <For each={GROUPS}>{([title, type, shape]) => <Shelf title={title} shape={shape} load={favorites(type)} />}</For>
            <Shelf title="Personnes" shape="portrait" load={() => shelfItems(Browse_persons({ query: { isFavorite: true } })).then(count)} />
            <Show when={empties() === GROUPS.length + 1}>
                <p class="empty">Aucun favori</p>
            </Show>
        </>
    );
}
