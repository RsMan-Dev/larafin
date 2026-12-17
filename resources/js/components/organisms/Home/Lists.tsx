import { createResource, For, Show } from 'solid-js';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { Playlists_entries } from '../../../api/apis/Playlists';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { itemHref, listItems, type Entry } from '../../../lib/items';
import { Shelf } from './Shelf';
import { t } from '../../../lib/i18n';

/** One home-style row per playlist, "watch later" first; a message when there is none. */
export default function Lists() {
    const [lists] = createResource(() =>
        listItems<Entry>(Items_indexUsersByUserId({ path: { userId: userId() }, query: { includeItemTypes: 'Playlist', recursive: true, sortBy: 'SortName' } })).then((items) => {
            const later = t('item.menu.watchLaterList');
            return [...items.filter((l) => l.Name === later), ...items.filter((l) => l.Name !== later)];
        }),
    );
    const entries = (id: string) => () => listItems<Entry>(Playlists_entries({ path: { playlistId: id }, query: { fields: FIELDS, ...IMAGE_QUERY } }));
    return (
        <>
            <For each={lists()}>{(l) => <Shelf title={l.Name ?? ''} href={itemHref(l)} shape="portrait" load={entries(l.Id)} />}</For>
            <Show when={lists()?.length === 0}>
                <p class="empty">{t('app.home.noLists')}</p>
            </Show>
        </>
    );
}
