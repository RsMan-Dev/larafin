import { createMemo, createResource } from 'solid-js';
import { api } from '../../lib/api';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, type Obj, loaded } from '../../components/organisms/Admin/ConfigForm';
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
    const [system, { mutate: setSystem }] = createResource(() => api<Obj>('/System/Configuration'));
    const [branding, { mutate: setBranding }] = createResource(() => api<Obj>('/System/Configuration/branding'));
    const [theme, { mutate: setTheme }] = createResource(() => api<Obj>('/System/Configuration/webtheme'));
    const locale = locales(() => true);
    const fields = createMemo(() => SERVER(locale));
    return (
        <AdminLayout section="general" title="Paramètres généraux">
            <div class="grid gap-10">
                <section class="grid gap-4">
                    <h2 class="section-title">Serveur</h2>
                    <ConfigForm
                        path="/System/Configuration"
                        value={loaded(system)}
                        error={system.error ?? locale.error()}
                        fields={fields()}
                        onSaved={(n) => setSystem(n)}
                    />
                </section>
                <section class="grid gap-4">
                    <h2 class="section-title">Apparence</h2>
                    <ConfigForm
                        path="/System/Configuration/webtheme"
                        value={loaded(theme)}
                        error={theme.error}
                        fields={THEME}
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
                    <ImagePicker path="/Branding/Splashscreen" show="/Branding/Splashscreen" />
                    <ConfigForm
                        path="/System/Configuration/branding"
                        value={loaded(branding)}
                        error={branding.error}
                        fields={BRANDING}
                        onSaved={(n) => setBranding(n)}
                    />
                </section>
            </div>
        </AdminLayout>
    );
}
