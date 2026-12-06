import { createSignal } from 'solid-js';
import { api } from '../../lib/api';
import CheckField from '../../components/molecules/CheckField';
import Step, { goNext, message, restoreApi } from '../../components/templates/WizardStep';

/** Remote access and automatic port mapping. */
export default function RemoteAccess() {
    restoreApi();
    const [remote, setRemote] = createSignal(true);
    const [mapping, setMapping] = createSignal(false);
    const [error, setError] = createSignal('');
    const next = () =>
        api('/Startup/RemoteAccess', { method: 'POST', body: { EnableRemoteAccess: remote(), EnableAutomaticPortMapping: mapping() } }).then(
            () => goNext('remoteaccess'),
            (e) => setError(message(e)),
        );
    return (
        <Step step="remoteaccess" title="Accès distant" error={error()} next={next}>
            <CheckField label="Autoriser les connexions à distance à ce serveur" checked={remote()} onChange={setRemote} />
            <CheckField label="Activer le mappage automatique des ports" checked={mapping()} onChange={setMapping} />
        </Step>
    );
}
