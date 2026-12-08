import { makeEventListener } from '@solid-primitives/event-listener';
import { createResource, createSignal, For, onMount, Show } from 'solid-js';
import { render } from 'solid-js/web';
import { userId } from '../../../lib/api';
import { Collections_add, Collections_store } from '../../../api/apis/Collections';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { Playlists_add, Playlists_store } from '../../../api/apis/Playlists';
import { Userdata_favoriteForUser, Userdata_playedForUser, Userdata_unfavoriteForUser, Userdata_unplayedForUser } from '../../../api/apis/Userdata';
import { Versions_merge } from '../../../api/apis/Versions';
import type { UserDataResource } from '../../../api/types.gen';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import { access } from '../ItemMenu/access';
import { deleteItems } from '../ItemMenu/Delete';
import { canRefreshMetadata, refreshItems } from '../ItemMenu/Refresh';
import { active, clear, markGone, patch, refresh, selectAll, selected } from './selectionStore';
import { fail } from './state';
import { t } from '../../../lib/i18n';


/** Dialog listing the user's collections or playlists, with a field to create a new one. */
function Target(props: { kind: 'BoxSet' | 'Playlist'; ids: string[]; onDone: () => void }) {
    const playlist = props.kind === 'Playlist';
    const [name, setName] = createSignal('');
    const [existing] = createResource(() =>
        Items_indexUsersByUserId({ path: { userId: userId() }, query: { includeItemTypes: props.kind, recursive: true, sortBy: 'SortName' } }).then(
            (r) => r.Items,
            () => [],
        ),
    );
    const run = (job: Promise<unknown>) => job.then(props.onDone, fail);
    const ids = props.ids.join(',');
    // Playlist creation takes its ids in the body, collection creation in the query.
    return (
        <Dialog title={playlist ? t('library.selection.addToPlaylist') : t('library.selection.addToCollection')} onClose={props.onDone}>
            <div class="mb-3 max-h-56 overflow-y-auto">
                <For each={existing() ?? []}>
                    {(item) => (
                        <button
                            type="button"
                            class="menu-item"
                            data-nav
                            onClick={() => void run(playlist ? Playlists_add({ path: { playlistId: item.Id }, query: { ids } }) : Collections_add({ path: { collectionId: item.Id }, query: { ids } }))}
                        >
                            {item.Name}
                        </button>
                    )}
                </For>
            </div>
            <label class="mb-2 block">
                <span class="sr-only">{t('library.selection.newName')}</span>
                <input
                    class="w-full"
                    placeholder={t('library.selection.newName')}
                    value={name()}
                    onInput={(e) => setName(e.currentTarget.value)}
                />
            </label>
            <button
                type="button"
                class="primary w-full"
                data-nav
                disabled={!name().trim()}
                onClick={() => void run(playlist ? Playlists_store({ body: { Name: name().trim(), Ids: props.ids } }) : Collections_store({ query: { name: name().trim(), ids } }))}
            >
                {t('library.selection.create')}
            </button>
        </Dialog>
    );
}

/** The bar shown while items are selected: cancel, count and a "more" menu of actions. */
export default function SelectionBar() {
    const [rights] = createResource(() => access().catch(() => null));
    const [target, setTarget] = createSignal<'BoxSet' | 'Playlist' | null>(null);
    const [more, setMore] = createSignal(false);
    const ids = () => selected().map((i) => i.Id);
    const mark = (call: (o: { path: { userId: string; itemId: string } }) => Promise<unknown>, data: Partial<UserDataResource>) => {
        const list = ids();
        Promise.all(list.map((id) => call({ path: { userId: userId(), itemId: id } }))).then(() => (patch(list, data), clear()), fail);
    };
    const remove = () => {
        void deleteItems(selected()).then((deleted) => {
            if (!deleted.length) return;
            markGone(deleted);
            clear();
            refresh();
        });
    };
    onMount(() =>
        makeEventListener(document, 'keydown', (e: KeyboardEvent) => {
            if (e.key !== 'Escape' || !active()) return;
            if (more()) setMore(false);
            else clear();
        }),
    );

    const item = (icon: string, label: string, onClick: () => void) => (
        <button type="button" class="menu-item" data-nav onClick={() => (setMore(false), onClick())}>
            <Icon name={icon} size={20} />
            <span>{label}</span>
        </button>
    );

    return (
        <>
            {
        active() && (
            <div class="anim-fade fixed inset-x-0 top-0 z-50 flex h-[5rem] items-center space-x-1 bg-header px-4">
                <button type="button" data-nav aria-label={t('common.cancel')} onClick={() => clear()}>
                    <Icon name="close" />
                </button>
                <span class="mr-4 shrink-0">{t('library.selection.count', { count: selected().length })}</span>
                <div class="relative ml-auto">
                    <button type="button" data-nav aria-label={t('library.card.more')} onClick={() => setMore(!more())}>
                        <Icon name="more_vert" size={20} />
                    </button>
                    {more() && (
                        <div class="popover absolute right-0 top-full z-30 mt-1 max-h-96 w-64 overflow-y-auto">
                            {item('select_all', t('library.selection.selectAll'), selectAll)}
                            {rights()?.collections && item('video_library', t('library.selection.addToCollection'), () => setTarget('BoxSet'))}
                            {item('playlist_add', t('library.selection.addToPlaylist'), () => setTarget('Playlist'))}
                            {rights()?.deletion && item('delete', t('common.delete'), remove)}
                            {rights()?.admin &&
                                item('merge_type', t('library.selection.mergeVersions'), () => {
                                    if (selected().length < 2) return fail(t('library.selection.mergeMin'));
                                    void Versions_merge({ query: { ids: ids().join(',') } }).then(() => (clear(), refresh()), fail);
                                })}
                            {item('check', t('library.card.played'), () => mark(Userdata_playedForUser, { Played: true }))}
                            {item('remove_done', t('library.card.unplayed'), () => mark(Userdata_unplayedForUser, { Played: false }))}
                            {item('favorite', t('library.card.favorite'), () => mark(Userdata_favoriteForUser, { IsFavorite: true }))}
                            {item('heart_broken', t('library.card.unfavorite'), () => mark(Userdata_unfavoriteForUser, { IsFavorite: false }))}
                            {!!selected()[0] && canRefreshMetadata(selected()[0], !!rights()?.admin) &&
                                item('refresh', t('library.selection.refreshMetadata'), () => {
                                    void refreshItems(selected()).then((queued) => {
                                        if (!queued) return;
                                        clear();
                                        refresh();
                                    });
                                })}
                        </div>
                    )}
                </div>
                <Show when={target()}>
                    {(kind) => <Target kind={kind()} ids={ids()} onDone={() => (setTarget(null), clear())} />}
                </Show>
            </div>
        )
            }
        </>
    );
}

let mounted = false;

/** Mounts the bar once, in its own node under body, so it floats above any page. */
export function mountSelectionBar() {
    if (mounted) return;
    mounted = true;
    render(() => <SelectionBar />, document.body.appendChild(document.createElement('div')));
}
