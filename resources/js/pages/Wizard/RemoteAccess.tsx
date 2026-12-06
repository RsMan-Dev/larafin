import { createSignal } from 'solid-js';
import { api } from '../../api';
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
            <label class="flex items-center space-x-3">
                <input type="checkbox" checked={remote()} onChange={(e) => setRemote(e.currentTarget.checked)} />
                Autoriser les connexions à distance à ce serveur
            </label>
            <label class="flex items-center space-x-3">
                <input type="checkbox" checked={mapping()} onChange={(e) => setMapping(e.currentTarget.checked)} />
                Activer le mappage automatique des ports
            </label>
        </Step>
    );
}
