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

const NEW = '';

type Target = 'BoxSet' | 'Playlist';

/** Picks an existing collection/playlist or names a new one, then adds the items; resolves true when done. */
function addTo(target: Target, items: Entry[]): Promise<boolean> {
    const playlist = target === 'Playlist';
    return openLayer<boolean>((done) => {
        const [lists] = createResource(() =>
            Items_index({ query: { includeItemTypes: target, recursive: true, sortBy: 'SortName' } }).then((r) => r.Items),
        );
        const [chosen, setChosen] = createSignal(NEW);
        const [name, setName] = createSignal('');
        const [pub, setPub] = createSignal(false);
        const [error, setError] = createSignal('');
        const [busy, setBusy] = createSignal(false);
        const ids = items.map((i) => i.Id);
        const run = () => {
            if (busy()) return;
            setBusy(true);
            const request = chosen()
                ? playlist
                    ? Playlists_add({ path: { playlistId: chosen() }, query: { ids: ids.join(',') } })
                    : Collections_add({ path: { collectionId: chosen() }, query: { ids: ids.join(',') } })
                : playlist
                  ? Playlists_store({ body: { Name: name(), Ids: ids, IsPublic: pub() } })
                  : Collections_store({ query: { name: name(), ids: ids.join(',') } });
            return request.then(() => done(true), () => (setBusy(false), setError(t('item.menu.addFailed'))));
        };
        return (
            <Dialog
                title={playlist ? t('item.menu.addToPlaylist') : t('item.menu.addToCollection')}
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" data-nav onClick={() => done(false)}>{t('common.cancel')}</button>
                        <button type="button" class="primary" data-nav disabled={busy() || (!chosen() && !name().trim())} onClick={() => void run()}>
                            {chosen() ? t('common.add') : t('item.menu.create')}
                        </button>
                    </>
                }
            >
                <select class="w-full" data-nav aria-label={t('item.menu.destination')} value={chosen()} onChange={(e) => setChosen(e.currentTarget.value)}>
                    <option value={NEW}>{playlist ? t('item.menu.newPlaylist') : t('item.menu.newCollection')}</option>
                    <For each={lists()}>{(l) => <option value={l.Id}>{l.Name}</option>}</For>
                </select>
                <Show when={!chosen()}>
                    <input class="w-full" data-nav aria-label={t('common.name')} placeholder={t('common.name')} value={name()} onInput={(e) => setName(e.currentTarget.value)} />
                    {playlist && <CheckField label={t('item.menu.playlistPublic')}checked={pub()} onChange={setPub} />}
                </Show>
                <Alert text={error()} />
            </Dialog>
        );
    });
}

export const addToCollection = (items: Entry[]) => addTo('BoxSet', items);
export const addToPlaylist = (items: Entry[]) => addTo('Playlist', items);
