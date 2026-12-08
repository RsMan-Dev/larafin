import { createSignal } from 'solid-js';
import { Startup_done } from '../../api/apis/Startup';
import CheckField from '../../components/molecules/CheckField';
import Step, { goNext, message, restoreApi } from '../../components/templates/WizardStep';
import { t } from '../../lib/i18n';

/** Remote access and automatic port mapping. */
export default function RemoteAccess() {
    restoreApi();
    const [remote, setRemote] = createSignal(true);
    const [mapping, setMapping] = createSignal(false);
    const [error, setError] = createSignal('');
    return (
        <Step
            step="remoteaccess"
            title={t('app.wizard.remoteAccess')}
            error={error()}
            next={() =>
                Startup_done({ body: { EnableRemoteAccess: remote(), EnableAutomaticPortMapping: mapping() } }).then(
                    () => goNext('remoteaccess'),
                    (e) => setError(message(e)),
                )
            }
        >
            <CheckField label={t('app.wizard.allowRemote')} checked={remote()} onChange={setRemote} />
            <CheckField label={t('app.wizard.portMapping')} checked={mapping()} onChange={setMapping} />
        </Step>
    );
}
