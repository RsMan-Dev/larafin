import { createSignal } from 'solid-js';
import { Playlists_show, Playlists_update } from '../../../api/apis/Playlists';
import type { Entry } from '../../../lib/items';
import { openLayer } from './host';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import { t } from '../../../lib/i18n';

/** Renames a playlist and sets whether it is public; resolves true when saved. */
export function editPlaylist(item: Entry): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [name, setName] = createSignal(item.Name);
        const [pub, setPub] = createSignal(false);
        // The item does not carry its openness: the playlist's details do, as jellyfin-web reads them.
        void Playlists_show({ path: { playlistId: item.Id } }).then((detail) => setPub(detail.OpenAccess), () => {});
        return (
            <Dialog
                title={t('item.menu.editPlaylist')}
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" data-nav onClick={() => done(false)}>{t('common.cancel')}</button>
                        <button type="button" class="primary" data-nav disabled={!name().trim()} onClick={() => void Playlists_update({ path: { playlistId: item.Id }, body: { Name: name(), IsPublic: pub() } }).then(() => done(true), () => done(false))}>{t('common.save')}</button>
                    </>
                }
            >
                <input class="w-full" data-nav aria-label={t('common.name')} value={name()} onInput={(e) => setName(e.currentTarget.value)} />
                <CheckField label={t('item.menu.playlistPublic')}checked={pub()} onChange={setPub} />
            </Dialog>
        );
    });
}
