import { createSignal } from 'solid-js';
import { api } from '../../../api';
import { Input, Save } from '../B/Field';
import { Banner, message } from '../B/Notice';
import Dialog from '../../Dialog';
import { pickFolder } from '../FolderBrowser';

/** Adds an XMLTV guide, by address or by path on the server; the server offers no other kind. */
export default function ProviderDialog(props: { onClose: () => void; onSaved: () => void }) {
    const [path, setPath] = createSignal('');
    const [error, setError] = createSignal<string | null>(null);

    const browse = async () => {
        const picked = await pickFolder({ title: 'Fichier XMLTV', includeFiles: true });
        if (picked) setPath(picked);
    };
    const save = async () => {
        try {
            await api('/LiveTv/ListingProviders', { method: 'POST', body: { Type: 'xmltv', Path: path().trim() } });
            props.onSaved();
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <Dialog title="Ajouter un fournisseur de guide (XMLTV)" onClose={props.onClose} footer={<button type="button" class="btn" data-nav onClick={props.onClose}>Fermer</button>}>
            <Banner error={error()} />
            <Input label="Adresse ou chemin du fichier XMLTV" value={path()} onInput={setPath} />
            <button type="button" class="focusable self-start rounded-full bg-white/5 px-4 py-1.5 text-sm" data-nav onClick={browse}>
                Parcourir le serveur
            </button>
            <Save onClick={save} />
        </Dialog>
    );
}
