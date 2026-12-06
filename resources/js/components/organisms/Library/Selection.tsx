import { makeEventListener } from '@solid-primitives/event-listener';
import { createResource, createSignal, For, onMount, Show } from 'solid-js';
import { render } from 'solid-js/web';
import { api, userId } from '../../../lib/api';
import { Versions_merge } from '../../../api/apis/Versions';
import { Userdata_favoriteForUser, Userdata_playedForUser, Userdata_unfavoriteForUser, Userdata_unplayedForUser } from '../../../api/apis/Userdata';
import { listItems } from '../../../lib/items';
import type { UserData } from '../../../types';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import { access } from '../ItemMenu/access';
import { deleteItems } from '../ItemMenu/Delete';
import { canRefreshMetadata, refreshItems } from '../ItemMenu/Refresh';
import { active, clear, markGone, patch, refresh, selectAll, selected } from './selectionStore';
import { fail } from './state';


/** Dialog listing the user's collections or playlists, with a field to create a new one. */
function Target(props: { kind: 'BoxSet' | 'Playlist'; ids: string[]; onDone: () => void }) {
    const playlist = props.kind === 'Playlist';
    const [name, setName] = createSignal('');
    const [existing] = createResource(() =>
        listItems(`/Users/${userId()}/Items`, { IncludeItemTypes: props.kind, Recursive: true, SortBy: 'SortName' }),
    );
    const run = (job: Promise<unknown>) => job.then(props.onDone, fail);
    const ids = props.ids.join(',');
    const base = playlist ? '/Playlists' : '/Collections';
    const add = (id: string) => run(api(`${base}/${id}/Items`, { method: 'POST', query: { Ids: ids, UserId: userId() } }));
    const create = () => run(api(base, { method: 'POST', query: { Name: name().trim(), Ids: ids, UserId: userId() } }));
    return (
        <Dialog title={playlist ? 'Ajouter à la playlist' : 'Ajouter à la collection'} onClose={props.onDone}>
            <div class="mb-3 max-h-56 overflow-y-auto">
                <For each={existing() ?? []}>
                    {(item) => (
                        <button type="button" class="menu-item" data-nav onClick={() => void add(item.Id)}>
                            {item.Name}
                        </button>
                    )}
                </For>
            </div>
            <label class="mb-2 block">
                <span class="sr-only">Nouveau nom</span>
                <input
                    class="w-full"
                    placeholder="Nouveau nom"
                    value={name()}
                    onInput={(e) => setName(e.currentTarget.value)}
                />
            </label>
            <button type="button" class="primary w-full" data-nav disabled={!name().trim()} onClick={() => void create()}>
                Créer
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
    const run = (fn: () => void) => () => (setMore(false), fn());
    const mark = (call: (o: { path: { user_id: string; id: string } }) => Promise<unknown>, data: Partial<UserData>) => {
        const list = ids();
        Promise.all(list.map((id) => call({ path: { user_id: userId(), id } }))).then(() => (patch(list, data), clear()), fail);
    };
    const merge = () => {
        if (selected().length < 2) return fail('Sélectionnez au moins deux éléments.');
        void Versions_merge({ query: { ids: ids().join(',') } }).then(() => (clear(), refresh()), fail);
    };
    const remove = () => {
        void deleteItems(selected()).then((deleted) => {
            if (!deleted.length) return;
            markGone(deleted);
            clear();
            refresh();
        });
    };
    const reload = () => {
        void refreshItems(selected()).then((queued) => {
            if (!queued) return;
            clear();
            refresh();
        });
    };
    const refreshable = () => {
        const first = selected()[0];
        return !!first && canRefreshMetadata(first, !!rights()?.admin);
    };
    const escape = (e: KeyboardEvent) => {
        if (e.key !== 'Escape' || !active()) return;
        if (more()) setMore(false);
        else clear();
    };
    onMount(() => makeEventListener(document, 'keydown', escape));

    const item = (icon: string, label: string, onClick: () => void) => (
        <button type="button" class="menu-item" data-nav onClick={run(onClick)}>
            <Icon name={icon} size={20} />
            <span>{label}</span>
        </button>
    );

    return (
        <Show when={active()}>
            <div class="anim-fade fixed inset-x-0 top-0 z-50 flex h-[5rem] items-center space-x-1 bg-header px-4">
                <button type="button" data-nav aria-label="Annuler" onClick={() => clear()}>
                    <Icon name="close" />
                </button>
                <span class="mr-4 shrink-0">{selected().length} sélectionné(s)</span>
                <div class="relative ml-auto">
                    <button type="button" data-nav aria-label="Plus" onClick={() => setMore(!more())}>
                        <Icon name="more_vert" size={20} />
                    </button>
                    <Show when={more()}>
                        <div class="popover absolute right-0 top-full z-30 mt-1 max-h-96 w-64 overflow-y-auto">
                            {item('select_all', 'Tout sélectionner', selectAll)}
                            <Show when={rights()?.collections}>{item('video_library', 'Ajouter à la collection', () => setTarget('BoxSet'))}</Show>
                            {item('playlist_add', 'Ajouter à la playlist', () => setTarget('Playlist'))}
                            <Show when={rights()?.deletion}>{item('delete', 'Supprimer', remove)}</Show>
                            <Show when={rights()?.admin}>{item('merge_type', 'Regrouper les versions', merge)}</Show>
                            {item('check', 'Vu', () => mark(Userdata_playedForUser, { Played: true }))}
                            {item('remove_done', 'Non vu', () => mark(Userdata_unplayedForUser, { Played: false }))}
                            {item('favorite', 'Favori', () => mark(Userdata_favoriteForUser, { IsFavorite: true }))}
                            {item('heart_broken', 'Retirer des favoris', () => mark(Userdata_unfavoriteForUser, { IsFavorite: false }))}
                            <Show when={refreshable()}>{item('refresh', 'Actualiser les métadonnées', reload)}</Show>
                        </div>
                    </Show>
                </div>
                <Show when={target()}>
                    {(kind) => <Target kind={kind()} ids={ids()} onDone={() => (setTarget(null), clear())} />}
                </Show>
            </div>
        </Show>
    );
}

let mounted = false;

/** Mounts the bar once, in its own node under body, so it floats above any page. */
export function mountSelectionBar() {
    if (mounted) return;
    mounted = true;
    render(() => <SelectionBar />, document.body.appendChild(document.createElement('div')));
}
