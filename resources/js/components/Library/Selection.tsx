import { createResource, createSignal, For, onCleanup, onMount, Show } from 'solid-js';
import { render } from 'solid-js/web';
import { api, userId } from '../../api';
import type { ItemsResult, UserData } from '../../types';
import Icon from '../Icon';
import { access } from '../ItemMenu/access';
import { deleteItems } from '../ItemMenu/Delete';
import { canRefreshMetadata, refreshItems } from '../ItemMenu/Refresh';
import { active, clear, markGone, patch, refresh, selectAll, selected } from './selectionStore';
import { fail } from './state';

const action = 'focusable flex shrink-0 items-center space-x-2 rounded-full px-3 py-1.5 text-sm hover:bg-white/10';
const row = 'focusable block w-full rounded px-3 py-2 text-left text-sm hover:bg-white/10';
const panel = 'absolute right-0 top-full z-30 mt-1 max-h-96 w-64 overflow-y-auto rounded-lg bg-panel p-2 shadow-xl';
const option = 'focusable flex w-full items-center space-x-2 rounded px-3 py-2 text-left text-sm hover:bg-white/10';

/** Dialog listing the user's collections or playlists, with a field to create a new one. */
function Target(props: { kind: 'BoxSet' | 'Playlist'; ids: string[]; onDone: () => void }) {
    const playlist = props.kind === 'Playlist';
    const [name, setName] = createSignal('');
    const [existing] = createResource(() =>
        api<ItemsResult>(`/Users/${userId()}/Items`, { query: { IncludeItemTypes: props.kind, Recursive: true, SortBy: 'SortName' } }).then((r) => r.Items, () => []),
    );
    const run = (job: Promise<unknown>) => job.then(props.onDone, fail);
    const ids = props.ids.join(',');
    const base = playlist ? '/Playlists' : '/Collections';
    const add = (id: string) => run(api(`${base}/${id}/Items`, { method: 'POST', query: { Ids: ids, UserId: userId() } }));
    const create = () => run(api(base, { method: 'POST', query: { Name: name().trim(), Ids: ids, UserId: userId() } }));
    const escape = (e: KeyboardEvent) => e.key === 'Escape' && props.onDone();
    onMount(() => document.addEventListener('keydown', escape));
    onCleanup(() => document.removeEventListener('keydown', escape));

    return (
        <div class="fixed inset-0 z-[60] grid place-items-center bg-black/60" onClick={props.onDone}>
            <div class="anim-pop w-80 max-w-[90vw] rounded-lg bg-panel p-4" role="dialog" onClick={(e) => e.stopPropagation()}>
                <h2 class="mb-3 text-lg">{playlist ? 'Ajouter à la playlist' : 'Ajouter à la collection'}</h2>
                <div class="mb-3 max-h-56 overflow-y-auto">
                    <For each={existing() ?? []}>
                        {(item) => (
                            <button type="button" class={row} data-nav onClick={() => void add(item.Id)}>
                                {item.Name}
                            </button>
                        )}
                    </For>
                </div>
                <input
                    class="focusable mb-2 w-full rounded bg-raised px-3 py-2 text-sm outline-none"
                    placeholder="Nouveau nom"
                    value={name()}
                    onInput={(e) => setName(e.currentTarget.value)}
                />
                <button type="button" class={`${row} bg-accent text-white disabled:opacity-40`} data-nav disabled={!name().trim()} onClick={() => void create()}>
                    Créer
                </button>
            </div>
        </div>
    );
}

/** The bar shown while items are selected: cancel, count and a "more" menu of actions. */
export default function SelectionBar() {
    const [rights] = createResource(() => access().catch(() => null));
    const [target, setTarget] = createSignal<'BoxSet' | 'Playlist' | null>(null);
    const [more, setMore] = createSignal(false);
    const ids = () => selected().map((i) => i.Id);
    const run = (fn: () => void) => () => (setMore(false), fn());
    const mark = (segment: 'PlayedItems' | 'FavoriteItems', method: 'POST' | 'DELETE', data: Partial<UserData>) => {
        const list = ids();
        Promise.all(list.map((id) => api(`/Users/${userId()}/${segment}/${id}`, { method }))).then(() => (patch(list, data), clear()), fail);
    };
    const merge = () => {
        if (selected().length < 2) return fail('Sélectionnez au moins deux éléments.');
        void api('/Videos/MergeVersions', { method: 'POST', query: { Ids: ids().join(',') } }).then(() => (clear(), refresh()), fail);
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
    onMount(() => document.addEventListener('keydown', escape));
    onCleanup(() => document.removeEventListener('keydown', escape));

    const item = (icon: string, label: string, onClick: () => void) => (
        <button type="button" class={option} data-nav onClick={run(onClick)}>
            <Icon name={icon} size={20} />
            <span>{label}</span>
        </button>
    );

    return (
        <Show when={active()}>
            <div class="anim-fade fixed inset-x-0 top-0 z-50 flex h-[5rem] items-center space-x-1 bg-header px-4">
                <button type="button" class={action} data-nav aria-label="Annuler" onClick={() => clear()}>
                    <Icon name="close" />
                </button>
                <span class="mr-4 shrink-0">{selected().length} sélectionné(s)</span>
                <div class="relative ml-auto">
                    <button type="button" class={action} data-nav aria-label="Plus" onClick={() => setMore(!more())}>
                        <Icon name="more_vert" size={20} />
                    </button>
                    <Show when={more()}>
                        <div class={panel}>
                            {item('select_all', 'Tout sélectionner', selectAll)}
                            <Show when={rights()?.collections}>{item('video_library', 'Ajouter à la collection', () => setTarget('BoxSet'))}</Show>
                            {item('playlist_add', 'Ajouter à la playlist', () => setTarget('Playlist'))}
                            <Show when={rights()?.deletion}>{item('delete', 'Supprimer', remove)}</Show>
                            <Show when={rights()?.admin}>{item('merge_type', 'Regrouper les versions', merge)}</Show>
                            {item('check', 'Vu', () => mark('PlayedItems', 'POST', { Played: true }))}
                            {item('remove_done', 'Non vu', () => mark('PlayedItems', 'DELETE', { Played: false }))}
                            {item('favorite', 'Favori', () => mark('FavoriteItems', 'POST', { IsFavorite: true }))}
                            {item('heart_broken', 'Retirer des favoris', () => mark('FavoriteItems', 'DELETE', { IsFavorite: false }))}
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
