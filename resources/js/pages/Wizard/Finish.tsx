import { createSignal } from 'solid-js';
import { Startup_complete } from '../../api/apis/Startup';
import Step, { message, rememberApi, restoreApi } from '../../components/templates/WizardStep';

/** The end: closes the wizard, then leaves for the sign-in page. */
export default function Finish() {
    restoreApi();
    const [error, setError] = createSignal('');
    const next = () =>
        Startup_complete().then(
            () => {
                rememberApi(null);
                location.assign('/web/login');
            },
            (e) => setError(message(e)),
        );
    return (
        <Step step="finish" title="Terminé" error={error()} next={next} nextLabel="Terminer">
            <p class="text-soft">Votre serveur est configuré. Connectez-vous avec le compte que vous venez de créer.</p>
        </Step>
    );
}
