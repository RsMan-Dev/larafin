import { t } from '../../../lib/i18n';
import { languages } from './common';
import { FieldsForm } from './fields';
import type { Field, State } from './fields';

const MODES = (): [string, string][] => [['Default', t('prefs.options.default')], ['Smart', t('prefs.subtitles.modes.smart')], ['OnlyForced', t('prefs.subtitles.modes.onlyForced')], ['Always', t('prefs.subtitles.modes.always')], ['None', t('common.none')]];
const BURN = (): [string, string][] => [['', t('prefs.options.auto')], ['onlyImageFormats', t('prefs.subtitles.burn.onlyImage')], ['allComplexFormats', t('prefs.subtitles.burn.complex')], ['all', t('prefs.subtitles.burn.all')]];
const SIZES = (): [string, string][] => [['0.75', t('prefs.subtitles.sizes.small')], ['1', t('prefs.subtitles.sizes.normal')], ['1.5', t('prefs.subtitles.sizes.large')], ['2', t('prefs.subtitles.sizes.extraLarge')], ['3', t('prefs.subtitles.sizes.huge')]];
const WEIGHTS = (): [string, string][] => [['normal', t('prefs.subtitles.weights.normal')], ['bold', t('prefs.subtitles.weights.bold')]];
const FONTS = (): [string, string][] => [['', t('prefs.options.default')], ['monospace', t('prefs.subtitles.fonts.monospace')], ['serif', t('prefs.subtitles.fonts.serif')], ['sans-serif', t('prefs.subtitles.fonts.sansSerif')], ['cursive', t('prefs.subtitles.fonts.cursive')], ['fantasy', t('prefs.subtitles.fonts.fantasy')]];
const SHADOWS = (): [string, string][] => [['none', t('prefs.subtitles.shadows.none')], ['raised', t('prefs.subtitles.shadows.raised')], ['depressed', t('prefs.subtitles.shadows.depressed')], ['uniform', t('prefs.subtitles.shadows.uniform')]];
const SHADOW_CSS: Record<string, string> = {
    none: 'none',
    raised: '0 1px 2px #000, 0 2px 3px #000',
    depressed: '0 -1px 1px #000',
    uniform: '1px 0 #000, -1px 0 #000, 0 1px #000, 0 -1px #000',
};

const fields = (): Field[] => [
    { key: 'SubtitleLanguagePreference', where: 'user', type: 'select', heading: t('prefs.subtitles.headings.subtitles'), label: t('prefs.subtitles.preferredLanguage'), options: languages() },
    {
        key: 'SubtitleMode', where: 'user', type: 'select', label: t('prefs.subtitles.mode'), options: MODES(), def: 'Default',
        help: t('prefs.subtitles.modeHelp'),
    },
    { key: 'subtitleBurnIn', where: 'local', type: 'select', label: t('prefs.subtitles.burnIn'), options: BURN(), help: t('prefs.subtitles.burnInHelp') },
    { key: 'alwaysBurnInSubtitleWhenTranscoding', where: 'local', type: 'check', label: t('prefs.subtitles.alwaysBurnIn') },
    { key: 'enablePgsRendering', where: 'local', type: 'check', label: t('prefs.subtitles.pgsRendering'), def: true },
    { key: 'subtitleTextSize', where: 'display', type: 'select', heading: t('prefs.subtitles.headings.style'), label: t('prefs.subtitles.size'), options: SIZES(), def: '1' },
    { key: 'subtitleTextWeight', where: 'display', type: 'select', label: t('prefs.subtitles.weight'), options: WEIGHTS(), def: 'normal' },
    { key: 'subtitleFont', where: 'display', type: 'select', label: t('prefs.subtitles.font'), options: FONTS() },
    { key: 'subtitleShadow', where: 'display', type: 'select', label: t('prefs.subtitles.shadow'), options: SHADOWS(), def: 'none' },
    { key: 'subtitleTextColor', where: 'display', type: 'color', label: t('prefs.subtitles.textColor'), def: '#ffffff' },
    { key: 'subtitleTextBackground', where: 'display', type: 'color', label: t('prefs.subtitles.backgroundColor'), def: '#000000' },
    { key: 'subtitleVerticalPosition', where: 'display', type: 'number', label: t('prefs.subtitles.verticalPosition'), def: '10' },
];

/** The sample line, drawn with the values being edited so a change shows before saving. */
function Preview(props: { state: State }) {
    const g = (key: string) => props.state.get(key) as string;
    return (
        <div class="relative h-40 overflow-hidden rounded-lg bg-black/80" aria-label={t('prefs.subtitles.preview')}>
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
                {t('prefs.subtitles.sample')}
            </span>
        </div>
    );
}

/** Language, mode, burn-in and appearance of subtitles, with a live preview. */
export default function Subtitles() {
    return <FieldsForm fields={fields()} after={(state) => <Preview state={state} />} />;
}
