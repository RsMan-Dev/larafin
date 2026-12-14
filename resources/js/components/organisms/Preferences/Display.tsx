import { usePage } from '../../../lib/inertia';
import { LOCALES, setLanguage, t } from '../../../lib/i18n';
import { FieldsForm } from './fields';
import type { Field, State } from './fields';
import type { SharedProps } from '../../../types';

const THEMES = (): [string, string][] => [['dark', t('prefs.display.themes.dark')], ['light', t('prefs.display.themes.light')], ['appletv', 'Apple TV'], ['blueradiance', 'Blue Radiance'], ['purplehaze', 'Purple Haze'], ['wmc', 'WMC']];
const NAMES: Record<string, string> = { fr: 'Français', en: 'English', de: 'Deutsch', es: 'Español', it: 'Italiano', pt: 'Português', nl: 'Nederlands', pl: 'Polski', ru: 'Русский', tr: 'Türkçe', zh: '中文', ja: '日本語', ko: '한국어' }; // i18n-ignore
const LANGUAGE = (): [string, string][] => [['', t('prefs.options.auto')], ...LOCALES.map((l): [string, string] => [l, NAMES[l] ?? l])];
const LOCALE = (): [string, string][] => [
    ['', t('prefs.display.sameAsLanguage')],
    ['fr', 'Français (France)'], // i18n-ignore
    ['fr-CA', 'Français (Canada)'], // i18n-ignore
    ['en-US', 'English (US)'], // i18n-ignore
    ['en-GB', 'English (UK)'], // i18n-ignore
    ['de', 'Deutsch'], // i18n-ignore
    ['es', 'Español'], // i18n-ignore
];
const LAYOUT = (): [string, string][] => [['auto', t('prefs.options.auto')], ['desktop', t('prefs.display.layouts.desktop')], ['tv', t('prefs.display.layouts.tv')], ['mobile', t('prefs.display.layouts.mobile')], ['experimental', t('prefs.display.layouts.experimental')]];
const SCREENSAVER = (): [string, string][] => [['none', t('common.none')], ['backdrop', t('prefs.display.screensavers.backdrop')], ['logo', t('prefs.display.screensavers.logo')]];

const fields = (): Field[] => [
    { key: 'language', where: 'display', type: 'select', heading: t('prefs.display.headings.localization'), label: t('prefs.display.language'), options: LANGUAGE() },
    { key: 'dateTimeLocale', where: 'display', type: 'select', label: t('prefs.display.dateTimeLocale'), options: LOCALE() },
    { key: 'layout', where: 'local', type: 'select', heading: t('prefs.display.headings.display'), label: t('prefs.display.layout'), options: LAYOUT(), def: 'auto', help: t('prefs.display.deviceOnly') },
    { key: 'appTheme', where: 'local', type: 'select', label: t('prefs.display.theme'), options: THEMES(), def: 'dark' },
    { key: 'dashboardTheme', where: 'local', type: 'select', label: t('prefs.display.dashboardTheme'), options: THEMES(), def: 'dark' },
    { key: 'screensaver', where: 'local', type: 'select', label: t('prefs.display.screensaver'), options: SCREENSAVER(), def: 'none' },
    { key: 'backdropScreensaverInterval', where: 'local', type: 'number', label: t('prefs.display.backdropInterval'), def: '5', help: t('prefs.display.backdropIntervalHelp') },
    { key: 'screensaverTime', where: 'local', type: 'number', label: t('prefs.display.screensaverTime'), def: '180', help: t('prefs.display.screensaverTimeHelp') },
    { key: 'libraryPageSize', where: 'display', type: 'number', label: t('prefs.display.libraryPageSize'), def: '100', help: t('prefs.display.libraryPageSizeHelp') },
    { key: 'fastFadein', where: 'display', type: 'check', label: t('prefs.display.fastAnimations') },
    { key: 'blurhash', where: 'display', type: 'check', label: t('prefs.display.blurhash'), def: true },
    { key: 'detailsBanner', where: 'display', type: 'check', label: t('prefs.display.detailsBanner'), def: true },
    { key: 'enableBackdrops', where: 'display', type: 'check', label: t('prefs.display.enableBackdrops') },
    { key: 'enableThemeSongs', where: 'display', type: 'check', label: t('prefs.display.enableThemeSongs') },
    { key: 'enableThemeVideos', where: 'display', type: 'check', label: t('prefs.display.enableThemeVideos') },
    { key: 'displayMissingEpisodes', where: 'display', type: 'check', label: t('prefs.display.missingEpisodes') },
    { key: 'customCss', where: 'display', type: 'area', label: t('prefs.display.customCss'), help: t('prefs.display.customCssHelp') },
    { key: 'localCustomCss', where: 'local', type: 'area', label: t('prefs.display.localCustomCss') },
    { key: 'maxDaysForNextUp', where: 'display', type: 'number', heading: t('prefs.display.headings.nextUp'), label: t('prefs.display.maxDaysForNextUp'), def: '365' },
    { key: 'enableRewatchingInNextUp', where: 'display', type: 'check', label: t('prefs.display.rewatchingInNextUp') },
    { key: 'useEpisodeImagesInNextUpAndResume', where: 'display', type: 'check', label: t('prefs.display.episodeImagesInNextUp') },
];

/** Every display setting of the reference, split between the server (DisplayPreferences) and this device. */
export default function Display() {
    const page = usePage<SharedProps>();
    const onSaved = (state: State) => {
        window.dispatchEvent(new Event('larafin:pref'));
        setLanguage(state.get('language'));
    };
    return <FieldsForm fields={page.props.is_admin ? fields() : fields().filter((f) => f.key !== 'dashboardTheme')} onSaved={onSaved} />;
}
