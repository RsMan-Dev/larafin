import { createResource, createSignal } from 'solid-js';
import { api } from '../../lib/api';
import { locales } from '../../components/organisms/Admin/locales';
import SelectField from '../../components/molecules/SelectField';
import Step, { goNext, message, rememberApi } from '../../components/templates/WizardStep';

type Language = { UICulture?: string };

/** Welcome and display language. */
export default function Start() {
    rememberApi(null);
    const lang = locales(() => true);
    const [saved] = createResource(() => api<Language>('/Startup/Configuration'));
    const [chosen, setChosen] = createSignal<string>();
    const [error, setError] = createSignal('');
    const value = () => chosen() ?? saved()?.UICulture ?? '';
    const next = () =>
        api('/Startup/Configuration', { method: 'POST', body: { UICulture: value() || undefined } }).then(() => goNext('start'), (e) => setError(message(e)));
    return (
        <Step step="start" title="Bienvenue sur larafin" error={error()} next={next}>
            <p class="text-soft">Quelques étapes pour configurer votre serveur. Commencez par choisir votre langue.</p>
            <SelectField label="Langue d'affichage" value={value()} options={[['', ''], ...lang.ui()]} onChange={setChosen} />
        </Step>
    );
}
