import { createSignal, For } from 'solid-js';
import { api } from '../../../api';
import type { BaseItem } from '../../../types';
import { openLayer } from './host';
import { Dialog } from './ui';

const MODES: [string, string][] = [
    ['scan', 'Rechercher les fichiers nouveaux ou modifiés'],
    ['missing', 'Rechercher les métadonnées manquantes'],
    ['all', 'Remplacer toutes les métadonnées'],
];

/** Whether the metadata of the item can be refreshed; mirrors jellyfin-web canRefreshMetadata. */
export const canRefreshMetadata = (item: BaseItem, admin: boolean): boolean =>
    admin &&
    item.CollectionType !== 'livetv' &&
    !['Timer', 'SeriesTimer', 'Program', 'TvChannel'].includes(item.Type) &&
    !(item.Type === 'Recording' && item.Status !== 'Completed') &&
    item.Id.indexOf('local') !== 0;

export function refreshItem(item: BaseItem): Promise<boolean> {
    return refreshItems([item]);
}

/** Asks how to refresh the items, then starts the refresh; resolves true when at least one was queued. */
export function refreshItems(items: BaseItem[]): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [mode, setMode] = createSignal('missing');
        const [images, setImages] = createSignal(false);
        const [trickplay, setTrickplay] = createSignal(false);
        const start = () => {
            const scan = mode() === 'scan';
            return Promise.all(items.map((item) => api(`/Items/${item.Id}/Refresh`, {
                method: 'POST',
                query: {
                    Recursive: true,
                    ImageRefreshMode: scan ? 'None' : 'FullRefresh',
                    MetadataRefreshMode: scan ? 'ValidationOnly' : 'FullRefresh',
                    ReplaceAllImages: !scan && images(),
                    RegenerateTrickplay: !scan && trickplay(),
                    ReplaceAllMetadata: mode() === 'all',
                },
            }).then(() => true, () => false))).then((queued) => done(queued.some(Boolean)));
        };
        return (
            <Dialog
                title="Actualiser les métadonnées"
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" class="btn" data-nav onClick={() => done(false)}>Annuler</button>
                        <button type="button" class="btn primary" data-nav onClick={() => void start()}>Actualiser</button>
                    </>
                }
            >
                <select class="field w-full" data-nav aria-label="Mode" value={mode()} onChange={(e) => setMode(e.currentTarget.value)}>
                    <For each={MODES}>{([value, label]) => <option value={value}>{label}</option>}</For>
                </select>
                <label class="flex items-center space-x-2 text-sm">
                    <input type="checkbox" data-nav disabled={mode() === 'scan'} checked={images()} onChange={(e) => setImages(e.currentTarget.checked)} />
                    <span>Remplacer les images existantes</span>
                </label>
                <label class="flex items-center space-x-2 text-sm">
                    <input type="checkbox" data-nav disabled={mode() === 'scan'} checked={trickplay()} onChange={(e) => setTrickplay(e.currentTarget.checked)} />
                    <span>Remplacer les images trickplay existantes</span>
                </label>
            </Dialog>
        );
    });
}
