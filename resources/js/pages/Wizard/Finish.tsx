import { createSignal } from 'solid-js';
import { Startup_complete } from '../../api/apis/Startup';
import Step, { message, rememberApi, restoreApi } from '../../components/templates/WizardStep';
import { t } from '../../lib/i18n';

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
        <Step step="finish" title={t('app.wizard.finishTitle')} error={error()} next={next} nextLabel={t('app.wizard.finish')}>
            <p class="text-soft">{t('app.wizard.finishText')}</p>
        </Step>
    );
}
