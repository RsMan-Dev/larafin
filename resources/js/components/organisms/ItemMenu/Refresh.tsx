import { createSignal, For } from 'solid-js';
import { Edit_refresh } from '../../../api/apis/Edit';
import type { Entry } from '../../../lib/items';
import { openLayer } from './host';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import { t } from '../../../lib/i18n';

const MODES: [string, string][] = [
    ['scan', 'item.menu.refresh.scan'],
    ['missing', 'item.menu.refresh.missing'],
    ['all', 'item.menu.refresh.all'],
];

/** Whether the metadata of the item can be refreshed; mirrors jellyfin-web canRefreshMetadata. */
export const canRefreshMetadata = (item: Entry, admin: boolean): boolean =>
    admin &&
    !('CollectionType' in item && item.CollectionType === 'livetv') &&
    !['Program', 'TvChannel'].includes(item.Type) &&
    !(item.Type === 'Recording' && item.Status !== 'Completed') &&
    item.Id.indexOf('local') !== 0;

export function refreshItem(item: Entry): Promise<boolean> {
    return refreshItems([item]);
}

/** Asks how to refresh the items, then starts the refresh; resolves true when at least one was queued. */
export function refreshItems(items: Entry[]): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [mode, setMode] = createSignal('missing');
        const [images, setImages] = createSignal(false);
        const [trickplay, setTrickplay] = createSignal(false);
        const start = () => {
            const scan = mode() === 'scan';
            return Promise.all(items.map((item) => Edit_refresh({
                path: { itemId: item.Id },
                query: {
                    metadataRefreshMode: scan ? 'ValidationOnly' : 'FullRefresh',
                    replaceAllImages: !scan && images(),
                    regenerateTrickplay: !scan && trickplay(),
                    replaceAllMetadata: mode() === 'all',
                },
            }).then(() => true, () => false))).then((queued) => done(queued.some(Boolean)));
        };
        return (
            <Dialog
                title={t('item.menu.refreshMetadata')}
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" data-nav onClick={() => done(false)}>{t('common.cancel')}</button>
                        <button type="button" class="primary" data-nav onClick={() => void start()}>{t('common.refresh')}</button>
                    </>
                }
            >
                <select class="w-full" data-nav aria-label={t('item.menu.refresh.mode')} value={mode()} onChange={(e) => setMode(e.currentTarget.value)}>
                    <For each={MODES}>{([value, label]) => <option value={value}>{t(label)}</option>}</For>
                </select>
                <CheckField label={t('item.menu.refresh.replaceImages')} disabled={mode() === 'scan'} checked={images()} onChange={setImages} />
                <CheckField label={t('item.menu.refresh.replaceTrickplay')}disabled={mode() === 'scan'} checked={trickplay()} onChange={setTrickplay} />
            </Dialog>
        );
    });
}
