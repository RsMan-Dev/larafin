import { usePage } from 'inertia-adapter-solid';
import { FieldsForm } from './fields';
import type { Field } from './fields';
import type { SharedProps } from '../../../types';

const THEMES: [string, string][] = [['dark', 'Sombre'], ['light', 'Clair'], ['appletv', 'Apple TV'], ['blueradiance', 'Blue Radiance'], ['purplehaze', 'Purple Haze'], ['wmc', 'WMC']];
const LANGUAGE: [string, string][] = [['', 'Auto'], ['fr', 'Français'], ['en-US', 'English']];
const LOCALE: [string, string][] = [['', 'Comme la langue'], ['fr', 'Français (France)'], ['fr-CA', 'Français (Canada)'], ['en-US', 'English (US)'], ['en-GB', 'English (UK)'], ['de', 'Deutsch'], ['es', 'Español']];
const LAYOUT: [string, string][] = [['auto', 'Auto'], ['desktop', 'Ordinateur'], ['tv', 'Télévision'], ['mobile', 'Mobile'], ['experimental', 'Expérimental']];
const SCREENSAVER: [string, string][] = [['none', 'Aucun'], ['backdrop', "Fonds d'écran"], ['logo', 'Logo']];

const FIELDS: Field[] = [
    { key: 'language', where: 'display', type: 'select', heading: 'Localisation', label: "Langue d'affichage", options: LANGUAGE },
    { key: 'dateTimeLocale', where: 'display', type: 'select', label: 'Format de date et d’heure', options: LOCALE },
    { key: 'layout', where: 'local', type: 'select', heading: 'Affichage', label: "Mode d'affichage", options: LAYOUT, def: 'auto', help: 'Propre à cet appareil.' },
    { key: 'appTheme', where: 'local', type: 'select', label: 'Thème', options: THEMES, def: 'dark' },
    { key: 'dashboardTheme', where: 'local', type: 'select', label: 'Thème du tableau de bord', options: THEMES, def: 'dark' },
    { key: 'customCss', where: 'display', type: 'area', label: 'CSS personnalisé', help: 'Appliqué sur tous vos appareils.' },
    { key: 'localCustomCss', where: 'local', type: 'area', label: 'CSS personnalisé de cet appareil' },
    { key: 'screensaver', where: 'local', type: 'select', label: 'Écran de veille', options: SCREENSAVER, def: 'none' },
    { key: 'backdropScreensaverInterval', where: 'local', type: 'number', label: 'Intervalle', def: '5', help: 'secondes entre deux fonds, 1 minimum' },
    { key: 'screensaverTime', where: 'local', type: 'number', label: "Délai avant l'écran de veille (secondes)", def: '180', help: 'secondes, 5 minimum' },
    { key: 'fastFadein', where: 'display', type: 'check', label: 'Animations rapides' },
    { key: 'blurhash', where: 'display', type: 'check', label: 'Afficher les aperçus floutés pendant le chargement des images', def: true },
    { key: 'detailsBanner', where: 'display', type: 'check', label: 'Afficher la bannière dans les détails', def: true },
    { key: 'libraryPageSize', where: 'display', type: 'number', label: 'Éléments par page dans les bibliothèques', def: '100', help: '0 désactive la pagination.' },
    { key: 'enableBackdrops', where: 'display', type: 'check', label: 'Afficher les images de fond' },
    { key: 'enableThemeSongs', where: 'display', type: 'check', label: 'Jouer les chansons thème' },
    { key: 'enableThemeVideos', where: 'display', type: 'check', label: 'Jouer les vidéos thème' },
    { key: 'displayMissingEpisodes', where: 'display', type: 'check', label: 'Afficher les épisodes manquants' },
    { key: 'maxDaysForNextUp', where: 'display', type: 'number', heading: 'À suivre', label: "Jours maximum dans « À suivre »", def: '365' },
    { key: 'enableRewatchingInNextUp', where: 'display', type: 'check', label: 'Proposer de revoir les séries terminées' },
    { key: 'useEpisodeImagesInNextUpAndResume', where: 'display', type: 'check', label: "Utiliser l'image de l'épisode dans « À suivre » et « Continuer »" },
];

/** Every display setting of the reference, split between the server (DisplayPreferences) and this device. */
export default function Display() {
    const page = usePage<SharedProps>();
    const onSaved = () => window.dispatchEvent(new Event('larafin:pref'));
    return <FieldsForm fields={page.props.is_admin ? FIELDS : FIELDS.filter((f) => f.key !== 'dashboardTheme')} onSaved={onSaved} />;
}
