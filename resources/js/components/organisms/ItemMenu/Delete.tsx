import { createSignal } from 'solid-js';
import { Deletion_destroy } from '../../../api/apis/Deletion';
import type { Entry } from '../../../lib/items';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import { openLayer } from './host';
import { t } from '../../../lib/i18n';

/** Confirms, then deletes the item from disk and library; resolves true once deleted. */
export function deleteItem(item: Entry): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [error, setError] = createSignal('');
        return (
            <Dialog
                title={item.Type === 'Playlist' ? t('item.menu.deletePlaylist') : t('common.delete')}
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" data-nav onClick={() => done(false)}>{t('common.cancel')}</button>
                        <button
                            type="button"
                            class="danger"
                            data-nav
                            onClick={() =>
                                void Deletion_destroy({ path: { itemId: item.Id } }).then(() => done(true), () => setError(t('item.menu.deleteFailed')))
                            }
                        >
                            {t('common.delete')}
                        </button>
                    </>
                }
            >
                <p class="text-soft">
                    {item.Type === 'Series' ? t('item.menu.deleteSeries') : t('item.menu.deleteFile')}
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
        // A partial failure keeps the dialog open: a retry deletes only what is left, closing reports what is gone.
        let left = items;
        const gone: string[] = [];
        return (
            <Dialog
                title={one ? (one.Type === 'Playlist' ? t('item.menu.deletePlaylist') : t('common.delete')) : t('item.menu.deleteItems')}
                onClose={() => done(gone)}
                footer={
                    <>
                        <button type="button" data-nav onClick={() => done(gone)}>{t('common.cancel')}</button>
                        <button
                            type="button"
                            class="danger"
                            data-nav
                            onClick={() =>
                                void Promise.all(left.map((item) => Deletion_destroy({ path: { itemId: item.Id } }).then(() => item.Id, () => ''))).then((ids) => {
                                    gone.push(...ids.filter((id) => id !== ''));
                                    left = left.filter((item) => !gone.includes(item.Id));
                                    if (left.length) setError(t('item.menu.deleteFailed'));
                                    else done(gone);
                                })
                            }
                        >
                            {t('common.delete')}
                        </button>
                    </>
                }
            >
                <p class="text-soft">
                    {!one
                        ? t('item.menu.deleteCount', { count: items.length })
                        : one.Type === 'Series'
                          ? t('item.menu.deleteSeries')
                          : t('item.menu.deleteFile')}
                </p>
                <Alert text={error()} />
            </Dialog>
        );
    });
}
