import { createResource, createSignal } from 'solid-js';
import { api } from '../../lib/api';
import { locales } from '../../components/organisms/Admin/locales';
import SelectField from '../../components/molecules/SelectField';
import Step, { goNext, message, restoreApi } from '../../components/templates/WizardStep';

type Language = { PreferredMetadataLanguage?: string; MetadataCountryCode?: string };

/** Language and country of the downloaded metadata. */
export default function Settings() {
    restoreApi();
    const lang = locales(() => true);
    const [saved] = createResource(() => api<Language>('/Startup/Configuration'));
    const [language, setLanguage] = createSignal<string>();
    const [country, setCountry] = createSignal<string>();
    const [error, setError] = createSignal('');
    const next = () =>
        api('/Startup/Configuration', {
            method: 'POST',
            body: {
                PreferredMetadataLanguage: language() ?? saved()?.PreferredMetadataLanguage,
                MetadataCountryCode: country() ?? saved()?.MetadataCountryCode,
            },
        }).then(() => goNext('settings'), (e) => setError(message(e)));
    return (
        <Step step="settings" title="Langue des métadonnées" error={error()} next={next}>
            <p class="text-soft">Choisissez la langue et le pays des informations téléchargées sur vos médias.</p>
            <SelectField label="Langue préférée" value={language() ?? saved()?.PreferredMetadataLanguage ?? ''} options={[['', ''], ...lang.language()]} onChange={setLanguage} />
            <SelectField label="Pays/Région" value={country() ?? saved()?.MetadataCountryCode ?? ''} options={[['', ''], ...lang.country()]} onChange={setCountry} />
        </Step>
    );
}
