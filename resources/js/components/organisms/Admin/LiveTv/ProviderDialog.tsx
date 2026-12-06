import { createSignal } from 'solid-js';
import { api } from '../../../../api';
import { Input, Save } from '../Field';
import { Banner, message } from '../Notice';
import Dialog from '../../../molecules/Dialog';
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
            <button type="button" class="btn self-start" data-nav onClick={browse}>
                Parcourir le serveur
            </button>
            <Save onClick={save} />
        </Dialog>
    );
}
