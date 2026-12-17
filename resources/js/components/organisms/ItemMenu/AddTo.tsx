import { createResource, createSignal, For, Show } from 'solid-js';
import { Items_index } from '../../../api/apis/Items';
import { Collections_add, Collections_store } from '../../../api/apis/Collections';
import { Playlists_add, Playlists_store } from '../../../api/apis/Playlists';
import type { Entry } from '../../../lib/items';
import { openLayer } from './host';
import Alert from '../../atoms/Alert';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import { t } from '../../../lib/i18n';
import { toast } from '../../../extensions/host';

type Target = 'BoxSet' | 'Playlist';

const listsOf = (target: Target) => Items_index({ query: { includeItemTypes: target, recursive: true, sortBy: 'SortName' } }).then((r) => r.Items);
const addIds = (target: Target, id: string, ids: string[]) =>
    target === 'Playlist' ? Playlists_add({ path: { playlistId: id }, query: { ids: ids.join(',') } }) : Collections_add({ path: { collectionId: id }, query: { ids: ids.join(',') } });

/** One row per existing collection/playlist, a click adds the items there; the last row names a new one. Resolves true when done. */
function addTo(target: Target, items: Entry[]): Promise<boolean> {
    const playlist = target === 'Playlist';
    return openLayer<boolean>((done) => {
        const [lists] = createResource(() => listsOf(target));
        const [name, setName] = createSignal('');
        const [pub, setPub] = createSignal(false);
        const [error, setError] = createSignal('');
        const [busy, setBusy] = createSignal(false);
        const ids = items.map((i) => i.Id);
        const placeholder = playlist ? t('item.menu.newPlaylist') : t('item.menu.newCollection');
        const send = (request: Promise<unknown>, into: string) => {
            if (busy()) return;
            setBusy(true);
            request.then(
                () => (toast(t('item.menu.addedTo', { name: into })), done(true)),
                () => (setBusy(false), setError(t('item.menu.addFailed'))),
            );
        };
        const create = () => {
            const n = name().trim();
            if (n) send(playlist ? Playlists_store({ body: { Name: n, Ids: ids, IsPublic: pub() } }) : Collections_store({ query: { name: n, ids: ids.join(',') } }), n);
        };
        return (
            <Dialog
                title={playlist ? t('item.menu.addToPlaylist') : t('item.menu.addToCollection')}
                onClose={() => done(false)}
                footer={<button type="button" data-nav onClick={() => done(false)}>{t('common.cancel')}</button>}
            >
                <Show when={lists()?.length}>
                    <div class="max-h-72 overflow-y-auto">
                        <For each={lists()}>
                            {(l) => (
                                <button type="button" class="menu-item" data-nav disabled={busy()} onClick={() => send(addIds(target, l.Id, ids), l.Name ?? '')}>
                                    <span class="material-icons mr-3 text-muted" aria-hidden="true">{playlist ? 'queue_music' : 'video_library'}</span>
                                    <span class="truncate">{l.Name}</span>
                                </button>
                            )}
                        </For>
                    </div>
                </Show>
                <form class="flex items-center gap-2" onSubmit={(e) => (e.preventDefault(), create())}>
                    <input class="min-w-0 flex-1" data-nav aria-label={placeholder} placeholder={placeholder} value={name()} onInput={(e) => setName(e.currentTarget.value)} />
                    <button type="submit" class="primary" data-nav disabled={busy() || !name().trim()}>{t('item.menu.create')}</button>
                </form>
                {playlist && <CheckField label={t('item.menu.playlistPublic')} checked={pub()} onChange={setPub} />}
                <Alert text={error()} />
            </Dialog>
        );
    });
}

export const addToCollection = (items: Entry[]) => addTo('BoxSet', items);
export const addToPlaylist = (items: Entry[]) => addTo('Playlist', items);

/** Adds to the user's "watch later" playlist, made on first use. shortcut: found by its name in the current language, a language change starts a new one. */
export async function watchLater(item: Entry): Promise<boolean> {
    const name = t('item.menu.watchLaterList');
    const own = (await listsOf('Playlist')).find((l) => l.Name === name);
    const request = own ? addIds('Playlist', own.Id, [item.Id]) : Playlists_store({ body: { Name: name, Ids: [item.Id], IsPublic: false } });
    return request.then(
        () => (toast(t('item.menu.addedTo', { name })), true),
        () => (toast(t('item.menu.addFailed'), 'error'), false),
    );
}
