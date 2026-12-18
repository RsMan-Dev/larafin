import { createSignal, For } from 'solid-js';
import { Browse_persons } from '../../../api/apis/Browse';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { listItems, type Entry } from '../../../lib/items';
import { Shelf } from './Shelf';
import { t } from '../../../lib/i18n';

const GROUPS = [
    ['app.types.movies', 'Movie', 'tall'],
    ['app.types.series', 'Series', 'tall'],
    ['app.types.episodes', 'Episode', 'wide'],
    ['app.types.collections', 'BoxSet', 'tall'],
    ['app.types.artists', 'MusicArtist', 'wide'],
    ['app.types.albums', 'MusicAlbum', 'wide'],
] as const;

/** The favourite items by type, then people; one message once every row came back empty. */
export default function Favorites() {
    const [empties, setEmpties] = createSignal(0);
    const count = (items: Entry[]) => (items.length || setEmpties((n) => n + 1), items);
    const favorites = (type: string) => () =>
        listItems<Entry>(
            Items_indexUsersByUserId({ path: { userId: userId() }, query: { filters: 'IsFavorite', recursive: true, includeItemTypes: type, sortBy: 'SortName', fields: FIELDS, ...IMAGE_QUERY } }),
        ).then(count);

    const people = () => listItems<Entry>(Browse_persons({ query: { isFavorite: true } })).then(count); // i18n-ignore

    return (
        <>
            <For each={GROUPS}>{([title, type, family]) => <Shelf title={t(title)} family={family} load={favorites(type)} />}</For>
            <Shelf title={t('app.types.people')} family="tall" load={people} />
            {empties() === GROUPS.length + 1 && <p class="empty">{t('app.home.noFavorites')}</p>}
        </>
    );
}
