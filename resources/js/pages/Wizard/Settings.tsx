import { createResource, createSignal } from 'solid-js';
import { Startup_configuration, Startup_updateConfiguration } from '../../api/apis/Startup';
import { locales } from '../../components/organisms/Admin/locales';
import SelectField from '../../components/molecules/SelectField';
import Step, { goNext, message, restoreApi } from '../../components/templates/WizardStep';
import { t } from '../../lib/i18n';

/** Language and country of the downloaded metadata. */
export default function Settings() {
    restoreApi();
    const lang = locales(() => true);
    const [saved] = createResource(() => Startup_configuration());
    const [language, setLanguage] = createSignal<string>();
    const [country, setCountry] = createSignal<string>();
    const [error, setError] = createSignal('');
    const next = () =>
        Startup_updateConfiguration({
            body: {
                PreferredMetadataLanguage: language() ?? saved()?.PreferredMetadataLanguage,
                MetadataCountryCode: country() ?? saved()?.MetadataCountryCode,
            },
        }).then(() => goNext('settings'), (e) => setError(message(e)));
    return (
        <Step step="settings" title={t('app.wizard.metadata')} error={error()} next={next}>
            <p class="text-soft">{t('app.wizard.metadataHelp')}</p>
            <SelectField label={t('app.wizard.metadataLanguage')} value={language() ?? saved()?.PreferredMetadataLanguage ?? ''} options={[['', ''], ...lang.language()]} onChange={setLanguage} />
            <SelectField label={t('app.wizard.metadataCountry')} value={country() ?? saved()?.MetadataCountryCode ?? ''} options={[['', ''], ...lang.country()]} onChange={setCountry} />
        </Step>
    );
}
