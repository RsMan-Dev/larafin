import { createResource, For, onCleanup, Show } from 'solid-js';
import { api, FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { formatRuntime } from '../../../lib/items';
import type { BaseItem, ItemsResult } from '../../../types';
import Icon from '../../atoms/Icon';
import { openItemMenu } from '../ItemMenu/open';
import { reorderable } from '../../../player/reorder';
import { playIds } from './playback';
import Shelf from '../../molecules/Shelf';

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

/** The entries of a playlist, reordered by dragging their handle (or Alt+Arrow); a click plays the list from that entry. */
export function Playlist(props: { id: string }) {
    const [items, { mutate, refetch }] = createResource(
        () => props.id,
        (id) => api<ItemsResult>(`/Playlists/${id}/Items`, { query: { UserId: userId(), Fields: 'PrimaryImageAspectRatio' } }).then((r) => r.Items, () => [] as BaseItem[]),
    );

    // Optimistic: the row moves at once; a failed call reloads the server's order.
    const move = (from: number, to: number) => {
        const list = [...(items() ?? [])];
        const [moved] = list.splice(from, 1);
        list.splice(to, 0, moved);
        mutate(list);
        api(`/Playlists/${props.id}/Items/${String(moved.PlaylistItemId)}/Move/${to}`, { method: 'POST' }).catch(() => refetch());
    };

    return (
        <Show when={items()?.length}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">Contenu</h2>
                <ol class="divide-y divide-line" ref={(el) => onCleanup(reorderable(el, { handle: '[data-handle]', item: 'li', onDrop: move }))}>
                    <For each={items()}>
                        {(t, i) => (
                            <li class="flex items-center">
                                <button type="button" data-handle class="bare focusable grid h-10 w-10 shrink-0 cursor-grab place-items-center text-muted" aria-label={`Déplacer ${t.Name}`}>
                                    <Icon name="drag_handle" />
                                </button>
                                <button type="button" class="bare focusable flex min-w-0 flex-1 justify-between space-x-4 px-3 py-2 text-left" data-nav onClick={() => playIds((items() ?? []).slice(i()).map((x) => x.Id))}>
                                    <span class="truncate">{`${i() + 1}. ${t.Name}`}</span>
                                    <span class="shrink-0 text-muted">{formatRuntime(t.RunTimeTicks)}</span>
                                </button>
                                <button
                                    type="button"
                                    data-nav
                                    class="icon"
                                    aria-label={`Plus pour ${t.Name}`}
                                    onClick={() => void openItemMenu(t, { playlistId: props.id }).then((o) => o !== 'none' && refetch())}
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
