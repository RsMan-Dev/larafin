import { createSignal } from 'solid-js';
import { api } from '../../api';
import Step, { goNext, message, restoreApi } from '../../components/Wizard/Step';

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
                <span>Autoriser les connexions à distance à ce serveur</span>
            </label>
            <label class="flex items-center space-x-3">
                <input type="checkbox" checked={mapping()} onChange={(e) => setMapping(e.currentTarget.checked)} />
                <span>Activer le mappage automatique des ports</span>
            </label>
        </Step>
    );
}
