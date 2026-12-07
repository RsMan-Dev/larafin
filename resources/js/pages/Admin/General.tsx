import { createMemo, createResource } from 'solid-js';
import { Dashboard_branding, Dashboard_show, Dashboard_update, Dashboard_updateBranding, Dashboard_updateWebTheme, Dashboard_webThemeSection } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';
import { Images_splashDestroy, Images_splashStore } from '../../api/apis/Images';
import ImagePicker from '../../components/molecules/ImagePicker';
import { locales } from '../../components/organisms/Admin/locales';

const SERVER = (locale: ReturnType<typeof locales>): Field[] => [
    { key: 'ServerName', label: 'Nom du serveur', kind: 'text' },
    { key: 'UICulture', label: 'Langue de l’interface', kind: 'select', options: locale.ui() },
    { key: 'QuickConnectAvailable', label: 'Autoriser la connexion rapide', kind: 'bool' },
    {
        key: 'PreferredMetadataLanguage',
        label: 'Langue de métadonnées préférée',
        kind: 'select',
        options: locale.language(),
    },
    { key: 'MetadataCountryCode', label: 'Pays/Région des métadonnées', kind: 'select', options: locale.country() },
    { key: 'CachePath', label: 'Dossier du cache', kind: 'text' },
    { key: 'MetadataPath', label: 'Dossier des métadonnées', kind: 'text' },
    { key: 'LibraryScanFanoutConcurrency', label: 'Analyses de bibliothèque en parallèle', kind: 'number' },
    { key: 'LibraryMetadataRefreshConcurrency', label: 'Actualisations de métadonnées en parallèle', kind: 'number' },
    { key: 'ParallelImageEncodingLimit', label: 'Encodages d’image en parallèle', kind: 'number' },
];
const BRANDING: Field[] = [
    { key: 'LoginDisclaimer', label: 'Avertissement sur la page de connexion', kind: 'area' },
    { key: 'CustomCss', label: 'CSS personnalisé', kind: 'area' },
];

const THEME: Field[] = [
    {
        key: 'Theme',
        label: 'Thème de l’interface web',
        kind: 'select',
        options: [
            ['jellyfin', 'Classique'],
            ['elegantfin', 'ElegantFin'],
        ],
    },
];

/** General settings: server, languages and paths, then the branding of the login page. */
export default function General() {
    const [system, { mutate: setSystem }] = createResource(() => Dashboard_show());
    const [branding, { mutate: setBranding }] = createResource(() => Dashboard_branding());
    const [theme, { mutate: setTheme }] = createResource(() => Dashboard_webThemeSection());
    const locale = locales(() => true);
    const fields = createMemo(() => SERVER(locale));
    return (
        <AdminLayout section="general" title="Paramètres généraux">
            <div class="grid gap-10">
                <section class="grid gap-4">
                    <h2 class="section-title">Serveur</h2>
                    <ConfigForm
                        value={loaded(system)}
                        error={system.error ?? locale.error()}
                        fields={fields()}
                        save={(d) => Dashboard_update({ body: d })}
                        onSaved={(n) => setSystem(n)}
                    />
                </section>
                <section class="grid gap-4">
                    <h2 class="section-title">Apparence</h2>
                    <ConfigForm
                        value={loaded(theme)}
                        error={theme.error}
                        fields={THEME}
                        save={(d) => Dashboard_updateWebTheme({ body: d })}
                        onSaved={(n) => {
                            setTheme(n);
                            document.documentElement.dataset.theme =
                                n.Theme === 'elegantfin' ? 'elegantfin' : 'jellyfin';
                        }}
                    />
                </section>
                <section class="grid gap-4">
                    <h2 class="section-title">Image de marque</h2>
                    <h3 class="text-sm text-muted">Écran de démarrage</h3>
                    <ImagePicker store={(data) => Images_splashStore({ body: data })} destroy={() => Images_splashDestroy()} show="/Branding/Splashscreen" />
                    <ConfigForm
                        value={loaded(branding)}
                        error={branding.error}
                        fields={BRANDING}
                        save={(d) => Dashboard_updateBranding({ body: d })}
                        onSaved={(n) => setBranding(n)}
                    />
                </section>
            </div>
        </AdminLayout>
    );
}
