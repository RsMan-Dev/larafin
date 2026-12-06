import { usePage } from 'inertia-adapter-solid';
import { createResource, createSignal, For, onCleanup, onMount, Show } from 'solid-js';
import { api, userId } from '../../api';
import type { ItemsResult, SharedProps } from '../../types';
import Icon from '../Icon';
import { fail } from './state';

const action = 'focusable flex shrink-0 items-center space-x-2 rounded-full px-3 py-1.5 text-sm hover:bg-white/10';
const row = 'focusable block w-full rounded px-3 py-2 text-left text-sm hover:bg-white/10';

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

/** The bar shown while items are selected: played, favorite, collection and playlist actions. */
export default function SelectionBar(props: { ids: string[]; onDone: (reload: boolean) => void }) {
    const page = usePage<SharedProps>();
    const [target, setTarget] = createSignal<'BoxSet' | 'Playlist' | null>(null);
    const each = (segment: string, method: string) =>
        Promise.all(props.ids.map((id) => api(`/Users/${userId()}/${segment}/${id}`, { method }))).then(() => props.onDone(true), fail);

    return (
        <div class="anim-fade fixed inset-x-0 top-0 z-50 flex h-[5rem] items-center space-x-1 overflow-x-auto bg-header px-4">
            <button type="button" class={action} data-nav aria-label="Annuler" onClick={() => props.onDone(false)}>
                <Icon name="close" />
            </button>
            <span class="mr-4 shrink-0">{props.ids.length} sélectionné(s)</span>
            <button type="button" class={action} data-nav onClick={() => void each('PlayedItems', 'POST')}>
                <Icon name="check" size={20} />
                <span>Vu</span>
            </button>
            <button type="button" class={action} data-nav onClick={() => void each('PlayedItems', 'DELETE')}>
                <Icon name="remove_done" size={20} />
                <span>Non vu</span>
            </button>
            <button type="button" class={action} data-nav onClick={() => void each('FavoriteItems', 'POST')}>
                <Icon name="favorite" size={20} />
                <span>Favori</span>
            </button>
            <button type="button" class={action} data-nav onClick={() => void each('FavoriteItems', 'DELETE')}>
                <Icon name="heart_broken" size={20} />
                <span>Retirer des favoris</span>
            </button>
            <Show when={page.props.is_admin}>
                <button type="button" class={action} data-nav onClick={() => setTarget('BoxSet')}>
                    <Icon name="video_library" size={20} />
                    <span>Collection</span>
                </button>
            </Show>
            <button type="button" class={action} data-nav onClick={() => setTarget('Playlist')}>
                <Icon name="playlist_add" size={20} />
                <span>Playlist</span>
            </button>
            <Show when={target()}>{(kind) => <Target kind={kind()} ids={props.ids} onDone={() => (setTarget(null), props.onDone(false))} />}</Show>
        </div>
    );
}
