import { createResource, createSignal } from 'solid-js';
import { Startup_configuration, Startup_updateConfiguration } from '../../api/apis/Startup';
import { locales } from '../../components/organisms/Admin/locales';
import SelectField from '../../components/molecules/SelectField';
import Step, { goNext, message, rememberApi } from '../../components/templates/WizardStep';
import { t } from '../../lib/i18n';

/** Welcome and display language. */
export default function Start() {
    rememberApi(null);
    const lang = locales(() => true);
    const [saved] = createResource(() => Startup_configuration());
    const [chosen, setChosen] = createSignal<string>();
    const [error, setError] = createSignal('');
    const value = () => chosen() ?? saved()?.UICulture ?? '';
    return (
        <Step
            step="start"
            title={t('app.wizard.welcome')}
            error={error()}
            next={() => Startup_updateConfiguration({ body: { UICulture: value() || undefined } }).then(() => goNext('start'), (e) => setError(message(e)))}
        >
            <p class="text-soft">{t('app.wizard.welcomeText')}</p>
            <SelectField label={t('app.wizard.displayLanguage')} value={value()} options={[['', ''], ...lang.ui()]} onChange={setChosen} />
        </Step>
    );
}
