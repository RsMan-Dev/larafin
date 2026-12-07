import { createResource, createSignal } from 'solid-js';
import { Startup_configuration, Startup_updateConfiguration } from '../../api/apis/Startup';
import { locales } from '../../components/organisms/Admin/locales';
import SelectField from '../../components/molecules/SelectField';
import Step, { goNext, message, rememberApi } from '../../components/templates/WizardStep';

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
            title="Bienvenue sur larafin"
            error={error()}
            next={() => Startup_updateConfiguration({ body: { UICulture: value() || undefined } }).then(() => goNext('start'), (e) => setError(message(e)))}
        >
            <p class="text-soft">Quelques étapes pour configurer votre serveur. Commencez par choisir votre langue.</p>
            <SelectField label="Langue d'affichage" value={value()} options={[['', ''], ...lang.ui()]} onChange={setChosen} />
        </Step>
    );
}
