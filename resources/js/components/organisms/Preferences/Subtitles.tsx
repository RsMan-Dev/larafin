import { LANGUAGES } from './common';
import { FieldsForm } from './fields';
import type { Field, State } from './fields';

const MODES: [string, string][] = [['Default', 'Par défaut'], ['Smart', 'Intelligent'], ['OnlyForced', 'Forcés uniquement'], ['Always', 'Toujours'], ['None', 'Aucun']];
const BURN: [string, string][] = [['', 'Auto'], ['onlyImageFormats', "Seulement les formats d'image"], ['allComplexFormats', 'Tous les formats complexes'], ['all', 'Tous']];
const SIZES: [string, string][] = [['0.75', 'Petite'], ['1', 'Normale'], ['1.5', 'Grande'], ['2', 'Très grande'], ['3', 'Énorme']];
const WEIGHTS: [string, string][] = [['normal', 'Normal'], ['bold', 'Gras']];
const FONTS: [string, string][] = [['', 'Par défaut'], ['monospace', 'Chasse fixe'], ['serif', 'Avec empattements'], ['sans-serif', 'Sans empattements'], ['cursive', 'Cursive'], ['fantasy', 'Fantaisie']];
const SHADOWS: [string, string][] = [['none', 'Aucune'], ['raised', 'Relief'], ['depressed', 'Creux'], ['uniform', 'Contour']];
const SHADOW_CSS: Record<string, string> = {
    none: 'none',
    raised: '0 1px 2px #000, 0 2px 3px #000',
    depressed: '0 -1px 1px #000',
    uniform: '1px 0 #000, -1px 0 #000, 0 1px #000, 0 -1px #000',
};

const FIELDS: Field[] = [
    { key: 'SubtitleLanguagePreference', where: 'user', type: 'select', heading: 'Sous-titres', label: 'Langue de sous-titrage préférée', options: LANGUAGES },
    {
        key: 'SubtitleMode', where: 'user', type: 'select', label: 'Mode des sous-titres', options: MODES, def: 'Default',
        help: 'Les sous-titres seront chargés selon les marqueurs par défaut et forcé dans les métadonnées intégrées. Les langues préférées seront utilisées quand plusieurs options sont disponibles.',
    },
    { key: 'subtitleBurnIn', where: 'local', type: 'select', label: 'Incruster les sous-titres', options: BURN, help: "Évite le transcodage de l'audio quand un sous-titre doit être incrusté." },
    { key: 'alwaysBurnInSubtitleWhenTranscoding', where: 'local', type: 'check', label: 'Toujours incruster lors du transcodage' },
    { key: 'enablePgsRendering', where: 'local', type: 'check', label: 'Rendre les sous-titres PGS dans le navigateur', def: true },
    { key: 'subtitleTextSize', where: 'display', type: 'select', heading: 'Style', label: 'Taille', options: SIZES, def: '1' },
    { key: 'subtitleTextWeight', where: 'display', type: 'select', label: 'Graisse', options: WEIGHTS, def: 'normal' },
    { key: 'subtitleFont', where: 'display', type: 'select', label: 'Police', options: FONTS },
    { key: 'subtitleTextColor', where: 'display', type: 'color', label: 'Couleur du texte', def: '#ffffff' },
    { key: 'subtitleTextBackground', where: 'display', type: 'color', label: 'Couleur du fond', def: '#000000' },
    { key: 'subtitleShadow', where: 'display', type: 'select', label: 'Ombre', options: SHADOWS, def: 'none' },
    { key: 'subtitleVerticalPosition', where: 'display', type: 'number', label: 'Position verticale (% depuis le bas)', def: '10' },
];

/** The sample line, drawn with the values being edited so a change shows before saving. */
function Preview(props: { state: State }) {
    const g = (key: string) => props.state.get(key) as string;
    return (
        <div class="relative h-40 overflow-hidden rounded-lg bg-black/80" aria-label="Aperçu du style">
            <span
                class="absolute left-1/2 -translate-x-1/2 whitespace-nowrap px-2"
                style={{
                    bottom: `${Number(g('subtitleVerticalPosition')) || 0}%`,
                    'font-size': `${Number(g('subtitleTextSize')) * 1.25}rem`,
                    'font-weight': g('subtitleTextWeight'),
                    'font-family': g('subtitleFont') || 'inherit',
                    color: g('subtitleTextColor'),
                    'background-color': g('subtitleTextBackground'),
                    'text-shadow': SHADOW_CSS[g('subtitleShadow')],
                }}
            >
                Voici un sous-titre d'exemple.
            </span>
        </div>
    );
}

/** Language, mode, burn-in and appearance of subtitles, with a live preview. */
export default function Subtitles() {
    return <FieldsForm fields={FIELDS} after={(state) => <Preview state={state} />} />;
}
