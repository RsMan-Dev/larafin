import { createSignal, For } from 'solid-js';
import { api } from '../../api';
import type { BaseItem } from '../../types';
import { openLayer } from './host';
import { BTN, Dialog, FIELD, PRIMARY } from './ui';

const MODES: [string, string][] = [
    ['scan', 'Rechercher les fichiers nouveaux ou modifiés'],
    ['missing', 'Rechercher les métadonnées manquantes'],
    ['all', 'Remplacer toutes les métadonnées'],
];

/** Asks how to refresh, then starts the refresh; resolves true when it was queued. */
export function refreshItem(item: BaseItem): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [mode, setMode] = createSignal('missing');
        const [images, setImages] = createSignal(false);
        const start = () => {
            const scan = mode() === 'scan';
            return api(`/Items/${item.Id}/Refresh`, {
                method: 'POST',
                query: {
                    Recursive: true,
                    ImageRefreshMode: scan ? 'None' : 'FullRefresh',
                    MetadataRefreshMode: scan ? 'ValidationOnly' : 'FullRefresh',
                    ReplaceAllImages: !scan && images(),
                    ReplaceAllMetadata: mode() === 'all',
                },
            }).then(() => done(true), () => done(false));
        };
        return (
            <Dialog
                title="Actualiser les métadonnées"
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" class={BTN} data-nav onClick={() => done(false)}>Annuler</button>
                        <button type="button" class={PRIMARY} data-nav onClick={() => void start()}>Actualiser</button>
                    </>
                }
            >
                <select class={FIELD} data-nav value={mode()} onChange={(e) => setMode(e.currentTarget.value)}>
                    <For each={MODES}>{([value, label]) => <option value={value}>{label}</option>}</For>
                </select>
                <label class="flex items-center space-x-2 text-sm">
                    <input type="checkbox" data-nav disabled={mode() === 'scan'} checked={images()} onChange={(e) => setImages(e.currentTarget.checked)} />
                    <span>Remplacer les images existantes</span>
                </label>
            </Dialog>
        );
    });
}
