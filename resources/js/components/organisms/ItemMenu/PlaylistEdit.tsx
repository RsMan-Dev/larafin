import { createSignal } from 'solid-js';
import { api } from '../../../api';
import type { BaseItem } from '../../../types';
import { openLayer } from './host';
import { Dialog } from './ui';

/** Renames a playlist and sets whether it is public; resolves true when saved. */
export function editPlaylist(item: BaseItem): Promise<boolean> {
    return openLayer<boolean>((done) => {
        const [name, setName] = createSignal(item.Name);
        const [pub, setPub] = createSignal(!!item.IsPublic);
        const save = () =>
            api(`/Playlists/${item.Id}`, { method: 'POST', body: { Name: name(), IsPublic: pub() } }).then(() => done(true), () => done(false));
        return (
            <Dialog
                title="Modifier la playlist"
                onClose={() => done(false)}
                footer={
                    <>
                        <button type="button" class="btn" data-nav onClick={() => done(false)}>Annuler</button>
                        <button type="button" class="btn primary" data-nav disabled={!name().trim()} onClick={() => void save()}>Enregistrer</button>
                    </>
                }
            >
                <input class="field w-full" data-nav aria-label="Nom" value={name()} onInput={(e) => setName(e.currentTarget.value)} />
                <label class="flex items-center space-x-2 text-sm">
                    <input type="checkbox" data-nav checked={pub()} onChange={(e) => setPub(e.currentTarget.checked)} />
                    <span>Playlist publique</span>
                </label>
            </Dialog>
        );
    });
}
