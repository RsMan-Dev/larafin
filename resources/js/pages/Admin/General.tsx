import { createMemo, createResource } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_branding, Dashboard_show, Dashboard_update, Dashboard_updateBranding, Dashboard_updateWebTheme, Dashboard_webThemeSection } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';
import { Images_splashDestroy, Images_splashStore } from '../../api/apis/Images';
import ImagePicker from '../../components/molecules/ImagePicker';
import { locales } from '../../components/organisms/Admin/locales';

const SERVER = (locale: ReturnType<typeof locales>): Field[] => [
    { key: 'ServerName', label: t('admin.general.serverName'), kind: 'text', wide: true },
    { key: 'QuickConnectAvailable', label: t('admin.general.quickConnect'), hint: t('admin.general.quickConnectHelp'), kind: 'bool' },
    { key: '', label: t('admin.general.sections.languages'), kind: 'section' },
    { key: 'UICulture', label: t('admin.general.uiLanguage'), hint: t('admin.general.uiLanguageHelp'), kind: 'select', options: locale.ui() },
    { key: 'PreferredMetadataLanguage', label: t('admin.general.metadataLanguage'), hint: t('admin.general.metadataLanguageHelp'), kind: 'select', options: locale.language() },
    { key: 'MetadataCountryCode', label: t('admin.general.metadataCountry'), hint: t('admin.general.metadataCountryHelp'), kind: 'select', options: locale.country(), wide: true },
    { key: '', label: t('admin.general.sections.paths'), kind: 'section' },
    { key: 'CachePath', label: t('admin.general.cachePath'), hint: t('admin.general.cachePathHelp'), kind: 'text', wide: true },
    { key: 'MetadataPath', label: t('admin.general.metadataPath'), hint: t('admin.general.metadataPathHelp'), kind: 'text', wide: true },
    { key: '', label: t('admin.general.sections.performance'), kind: 'section' },
    { key: 'LibraryScanFanoutConcurrency', label: t('admin.general.scanConcurrency'), hint: t('admin.general.scanConcurrencyHelp'), kind: 'number', empty: 0, placeholder: t('admin.automatic') },
    { key: 'LibraryMetadataRefreshConcurrency', label: t('admin.general.refreshConcurrency'), hint: t('admin.general.refreshConcurrencyHelp'), kind: 'number', empty: 0, placeholder: t('admin.automatic') },
    { key: 'ParallelImageEncodingLimit', label: t('admin.general.imageConcurrency'), hint: t('admin.general.imageConcurrencyHelp'), kind: 'number', empty: 0, placeholder: t('admin.automatic'), wide: true },
];
const BRANDING = (): Field[] => [
    { key: 'LoginDisclaimer', label: t('admin.general.loginDisclaimer'), hint: t('admin.general.loginDisclaimerHelp'), kind: 'area' },
    { key: 'CustomCss', label: t('admin.general.customCss'), hint: t('admin.general.customCssHelp'), kind: 'area' },
];

const THEME = (): Field[] => [
    {
        key: 'Theme',
        label: t('admin.general.theme'),
        kind: 'select',
        wide: true,
        options: [
            ['jellyfin', t('admin.general.classic')],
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
        <AdminLayout section="general" title={t('admin.general.title')}>
            <div class="grid gap-10">
                <section class="grid gap-4">
                    <h2 class="section-title">{t('admin.general.server')}</h2>
                    <ConfigForm
                        value={loaded(system)}
                        error={system.error ?? locale.error()}
                        fields={fields()}
                        save={(d) => Dashboard_update({ body: d })}
                        onSaved={setSystem}
                    />
                </section>
                <section class="grid gap-4">
                    <h2 class="section-title">{t('admin.general.appearance')}</h2>
                    <ConfigForm
                        value={loaded(theme)}
                        error={theme.error}
                        fields={THEME()}
                        save={(d) => Dashboard_updateWebTheme({ body: d })}
                        onSaved={(n) => {
                            setTheme(n);
                            document.documentElement.dataset.theme =
                                n.Theme === 'elegantfin' ? 'elegantfin' : 'jellyfin';
                        }}
                    />
                </section>
                <section class="grid gap-4">
                    <h2 class="section-title">{t('admin.general.branding')}</h2>
                    <h3 class="text-sm text-muted">{t('admin.general.splash')}</h3>
                    <ImagePicker store={(data) => Images_splashStore({ body: data })} destroy={Images_splashDestroy} show="/Branding/Splashscreen" />
                    <ConfigForm
                        value={loaded(branding)}
                        error={branding.error}
                        fields={BRANDING()}
                        save={(d) => Dashboard_updateBranding({ body: d })}
                        onSaved={setBranding}
                    />
                </section>
            </div>
        </AdminLayout>
    );
}
