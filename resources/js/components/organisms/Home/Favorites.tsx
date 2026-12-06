import { createSignal, For, Show } from 'solid-js';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { listItems } from '../../../lib/items';
import type { BaseItem } from '../../../types';
import { Shelf } from './Shelf';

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
    const count = (items: BaseItem[]) => (items.length || setEmpties((n) => n + 1), items);
    const favorites = (type: string) => () =>
        listItems(`/Users/${userId()}/Items`, { Filters: 'IsFavorite', Recursive: true, IncludeItemTypes: type, SortBy: 'SortName', Fields: FIELDS, ...IMAGE_QUERY }).then(count);

    return (
        <>
            <For each={GROUPS}>{([title, type, shape]) => <Shelf title={title} shape={shape} load={favorites(type)} />}</For>
            <Shelf title="Personnes" shape="portrait" load={() => listItems('/Persons', { userId: userId(), IsFavorite: true }).then(count)} />
            <Show when={empties() === GROUPS.length + 1}>
                <p class="empty">Aucun favori</p>
            </Show>
        </>
    );
}
