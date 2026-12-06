import { createSignal, Show } from 'solid-js';
import { api } from '../../api';
import type { BaseItem } from '../../types';
import { openLayer } from './host';
import { BTN, Dialog } from './ui';

/** Confirms, then deletes the item from disk and library; resolves true once deleted. */
export function deleteItem(item: BaseItem): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [error, setError] = createSignal('');
        const remove = () =>
            api(`/Items/${item.Id}`, { method: 'DELETE' }).then(() => done(true), () => setError('La suppression a échoué.'));
        return (
            <Dialog
                title={item.Type === 'Playlist' ? 'Supprimer la playlist' : 'Supprimer'}
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" class={BTN} data-nav onClick={() => done(false)}>Annuler</button>
                        <button type="button" class="focusable rounded-full bg-red-600 px-4 py-2 text-sm font-medium text-white" data-nav onClick={() => void remove()}>
                            Supprimer
                        </button>
                    </>
                }
            >
                <p class="text-soft">
                    {item.Type === 'Series'
                        ? 'Cela supprimera la série, tous ses épisodes et leurs fichiers du disque et de votre bibliothèque. Continuer ?'
                        : 'Cela supprimera le fichier du disque et de votre bibliothèque. Continuer ?'}
                </p>
                <Show when={error()}>{(e) => <p class="text-red-400">{e()}</p>}</Show>
            </Dialog>
        );
    });
}

/** Confirms, then deletes the items from disk and library; resolves the ids actually deleted. */
export function deleteItems(items: BaseItem[]): Promise<string[]> {
    return openLayer<string[]>((done) => {
        const [error, setError] = createSignal('');
        const one = items.length === 1 ? items[0] : undefined;
        const remove = () =>
            Promise.all(items.map((item) => api(`/Items/${item.Id}`, { method: 'DELETE' }).then(() => item.Id, () => ''))).then((ids) => {
                const deleted = ids.filter((id) => id !== '');
                if (deleted.length < items.length) setError('La suppression a échoué.');
                done(deleted);
            });
        return (
            <Dialog
                title={one ? (one.Type === 'Playlist' ? 'Supprimer la playlist' : 'Supprimer') : 'Supprimer les éléments'}
                onClose={() => done([])}
                footer={
                    <>
                        <button type="button" class={BTN} data-nav onClick={() => done([])}>Annuler</button>
                        <button type="button" class="focusable rounded-full bg-red-600 px-4 py-2 text-sm font-medium text-white" data-nav onClick={() => void remove()}>
                            Supprimer
                        </button>
                    </>
                }
            >
                <p class="text-soft">
                    {!one
                        ? `Cela supprimera ${items.length} éléments du disque et de votre bibliothèque. Continuer ?`
                        : one.Type === 'Series'
                          ? 'Cela supprimera la série, tous ses épisodes et leurs fichiers du disque et de votre bibliothèque. Continuer ?'
                          : 'Cela supprimera le fichier du disque et de votre bibliothèque. Continuer ?'}
                </p>
                <Show when={error()}>{(e) => <p class="text-red-400">{e()}</p>}</Show>
            </Dialog>
        );
    });
}
