import { createResource, For, onCleanup, Show } from 'solid-js';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { Playlists_entries, Playlists_moveItem } from '../../../api/apis/Playlists';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import type { ItemsIndexUsersByUserIdData } from '../../../api/types.gen';
import { formatRuntime, listItems } from '../../../lib/items';
import type { Entry } from '../../../lib/items';
import Icon from '../../atoms/Icon';
import { openItemMenu } from '../ItemMenu/open';
import { reorderable } from '../../../player/reorder';
import { playIds } from './playback';
import Shelf from '../../molecules/Shelf';
import { t } from '../../../lib/i18n';

const PAGE = { limit: 100, sortBy: 'SortName', fields: FIELDS, ...IMAGE_QUERY };

/** A grid's items: the user's library query, one call per shelf. */
const browse = (query: NonNullable<ItemsIndexUsersByUserIdData['query']>) => () =>
    listItems<Entry>(Items_indexUsersByUserId({ path: { userId: userId() }, query }));

/** What carries a person, genre or studio, one grid per type as the reference groups them. */
export function Related(props: { id: string; by: 'PersonIds' | 'GenreIds' | 'StudioIds' }) {
    const by = props.by === 'PersonIds' ? { personIds: props.id } : props.by === 'GenreIds' ? { genreIds: props.id } : { studioIds: props.id };
    const query = (type: string) => ({ ...PAGE, ...by, recursive: true, includeItemTypes: type });

    return (
        <For each={GROUPS.filter(([, type]) => type !== 'BoxSet')}>
            {([title, type]) => <Shelf title={t(title)} grid shape={type === 'MusicAlbum' ? 'square' : undefined} load={browse(query(type))} />}
        </For>
    );
}

const GROUPS: [string, string][] = [
    ['item.details.collection.groups.movies', 'Movie'],
    ['item.details.collection.groups.series', 'Series'],
    ['item.details.collection.groups.episodes', 'Episode'],
    ['item.details.collection.groups.albums', 'MusicAlbum'],
    ['item.details.collection.groups.books', 'Book'],
    ['item.details.collection.groups.collections', 'BoxSet'],
];

/** The children of a box set, one grid per type as the reference groups them. */
export function Children(props: { id: string }) {
    const query = (type: string) => ({ ...PAGE, parentId: props.id, includeItemTypes: type });

    return (
        <>
            <For each={GROUPS}>{([title, type]) => <Shelf title={t(title)} grid shape={type === 'MusicAlbum' ? 'square' : undefined} load={browse(query(type))} />}</For>
            <Shelf title={t('item.details.collection.videos')} grid load={browse({ ...PAGE, parentId: props.id, mediaTypes: 'Video', excludeItemTypes: 'Movie,Episode' })} />
        </>
    );
}

/** The albums of a music artist. */
export function Albums(props: { id: string }) {
    const query = { ...PAGE, artistIds: props.id, recursive: true, includeItemTypes: 'MusicAlbum' };
    return <Shelf title={t('item.details.collection.groups.albums')} grid shape="square" load={browse(query)} />;
}

/** The entries of a playlist, reordered by dragging their handle (or Alt+Arrow); a click plays the list from that entry. */
export function Playlist(props: { id: string }) {
    const [items, { mutate, refetch }] = createResource(
        () => props.id,
        (id) => listItems(Playlists_entries({ path: { playlistId: id }, query: { fields: 'PrimaryImageAspectRatio' } })),
    );

    // Optimistic: the row moves at once; a failed call reloads the server's order.
    const move = (from: number, to: number) => {
        const list = [...(items() ?? [])];
        const [moved] = list.splice(from, 1);
        list.splice(to, 0, moved);
        mutate(list);
        Playlists_moveItem({ path: { playlistId: props.id, itemId: String(moved.PlaylistItemId), newIndex: to } }).catch(() => refetch());
    };

    return (
        <Show when={items()?.length}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">{t('item.details.collection.content')}</h2>
                <ol class="divide-y divide-line" ref={(el) => onCleanup(reorderable(el, { handle: '[data-handle]', item: 'li', onDrop: move }))}>
                    <For each={items()}>
                        {(entry, i) => (
                            <li class="flex items-center">
                                <button type="button" data-handle class="bare focusable grid h-10 w-10 shrink-0 cursor-grab place-items-center text-muted" aria-label={t('item.details.collection.move', { name: entry.Name ?? '' })}>
                                    <Icon name="drag_handle" />
                                </button>
                                <button type="button" class="bare focusable flex min-w-0 flex-1 justify-between space-x-4 px-3 py-2 text-left" data-nav onClick={() => playIds((items() ?? []).slice(i()).map((x) => x.Id))}>
                                    <span class="truncate">{`${i() + 1}. ${entry.Name}`}</span>
                                    <span class="shrink-0 text-muted">{formatRuntime(entry.RunTimeTicks)}</span>
                                </button>
                                <button
                                    type="button"
                                    data-nav
                                    class="icon"
                                    aria-label={t('item.details.collection.more', { name: entry.Name ?? '' })}
                                    onClick={() => void openItemMenu(entry, { playlistId: props.id }).then((o) => o !== 'none' && refetch())}
                                >
                                    <Icon name="more_vert" />
                                </button>
                            </li>
                        )}
                    </For>
                </ol>
            </section>
        </Show>
    );
}
