import { createResource, createSignal, For, Show } from 'solid-js';
import { api, userId } from '../../../api';
import type { BaseItem, ItemsResult } from '../../../types';
import { openLayer } from './host';
import { Dialog } from './ui';

const NEW = '';
const AUDIO = ['Audio', 'MusicAlbum', 'MusicArtist', 'MusicGenre'];

type Target = 'BoxSet' | 'Playlist';

/** Picks an existing collection/playlist or names a new one, then adds the items; resolves true when done. */
function addTo(target: Target, items: BaseItem[]): Promise<boolean> {
    const playlist = target === 'Playlist';
    return openLayer<boolean>((done) => {
        const [lists] = createResource(() =>
            api<ItemsResult>('/Items', {
                query: { IncludeItemTypes: target, Recursive: true, SortBy: 'SortName', userId: userId() },
            }).then((r) => r.Items),
        );
        const [chosen, setChosen] = createSignal(NEW);
        const [name, setName] = createSignal('');
        const [pub, setPub] = createSignal(false);
        const [error, setError] = createSignal('');
        const ids = items.map((i) => i.Id);
        const run = () => {
            const base = playlist ? '/Playlists' : '/Collections';
            const request = chosen()
                ? api(`${base}/${chosen()}/Items`, { method: 'POST', query: { ids: ids.join(','), userId: userId() } })
                : playlist
                  ? api(base, {
                        method: 'POST',
                        body: { Name: name(), Ids: ids, UserId: userId(), IsPublic: pub(), MediaType: AUDIO.includes(items[0]?.Type) ? 'Audio' : 'Video' },
                    })
                  : api(base, { method: 'POST', query: { name: name(), ids: ids.join(',') } });
            return request.then(() => done(true), () => setError('L’ajout a échoué.'));
        };
        return (
            <Dialog
                title={playlist ? 'Ajouter à une playlist' : 'Ajouter à une collection'}
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" class="btn" data-nav onClick={() => done(false)}>Annuler</button>
                        <button type="button" class="btn primary" data-nav disabled={!chosen() && !name().trim()} onClick={() => void run()}>
                            {chosen() ? 'Ajouter' : 'Créer'}
                        </button>
                    </>
                }
            >
                <select class="field w-full" data-nav aria-label="Destination" value={chosen()} onChange={(e) => setChosen(e.currentTarget.value)}>
                    <option value={NEW}>{playlist ? 'Nouvelle playlist' : 'Nouvelle collection'}</option>
                    <For each={lists()}>{(l) => <option value={l.Id}>{l.Name}</option>}</For>
                </select>
                <Show when={!chosen()}>
                    <input class="field w-full" data-nav aria-label="Nom" placeholder="Nom" value={name()} onInput={(e) => setName(e.currentTarget.value)} />
                    <Show when={playlist}>
                        <label class="flex items-center space-x-2 text-sm">
                            <input type="checkbox" data-nav checked={pub()} onChange={(e) => setPub(e.currentTarget.checked)} />
                            <span>Playlist publique</span>
                        </label>
                    </Show>
                </Show>
                <Show when={error()}>{(e) => <p class="text-red-400">{e()}</p>}</Show>
            </Dialog>
        );
    });
}

export const addToCollection = (items: BaseItem[]) => addTo('BoxSet', items);
export const addToPlaylist = (items: BaseItem[]) => addTo('Playlist', items);
