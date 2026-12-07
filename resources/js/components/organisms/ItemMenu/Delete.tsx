import { createSignal } from 'solid-js';
import { Deletion_destroy } from '../../../api/apis/Deletion';
import type { Entry } from '../../../lib/items';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import { openLayer } from './host';

/** Confirms, then deletes the item from disk and library; resolves true once deleted. */
export function deleteItem(item: Entry): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [error, setError] = createSignal('');
        return (
            <Dialog
                title={item.Type === 'Playlist' ? 'Supprimer la playlist' : 'Supprimer'}
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" data-nav onClick={() => done(false)}>Annuler</button>
                        <button
                            type="button"
                            class="danger"
                            data-nav
                            onClick={() =>
                                void Deletion_destroy({ path: { itemId: item.Id } }).then(() => done(true), () => setError('La suppression a échoué.'))
                            }
                        >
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
                <Alert text={error()} />
            </Dialog>
        );
    });
}

/** Confirms, then deletes the items from disk and library; resolves the ids actually deleted. */
export function deleteItems(items: Entry[]): Promise<string[]> {
    return openLayer<string[]>((done) => {
        const [error, setError] = createSignal('');
        const one = items.length === 1 ? items[0] : undefined;
        return (
            <Dialog
                title={one ? (one.Type === 'Playlist' ? 'Supprimer la playlist' : 'Supprimer') : 'Supprimer les éléments'}
                onClose={() => done([])}
                footer={
                    <>
                        <button type="button" data-nav onClick={() => done([])}>Annuler</button>
                        <button
                            type="button"
                            class="danger"
                            data-nav
                            onClick={() =>
                                void Promise.all(items.map((item) => Deletion_destroy({ path: { itemId: item.Id } }).then(() => item.Id, () => ''))).then((ids) => {
                                    const deleted = ids.filter((id) => id !== '');
                                    if (deleted.length < items.length) setError('La suppression a échoué.');
                                    done(deleted);
                                })
                            }
                        >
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
                <Alert text={error()} />
            </Dialog>
        );
    });
}
