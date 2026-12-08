import { For, createResource } from 'solid-js';
import { Items_userViews } from '../../../api/apis/Items';
import type { View } from '../../../api/types.gen';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { Loaded } from './common';
import CheckField from '../../molecules/CheckField';
import { FieldsForm } from './fields';
import type { Field, State } from './fields';

const SECTIONS = (): [string, string][] => [
    ['smallLibraryTiles', t('prefs.home.sections.myMedia')],
    ['resume', t('prefs.home.sections.resume')],
    ['resumeaudio', t('prefs.home.sections.resumeAudio')],
    ['resumebook', t('prefs.home.sections.resumeBook')],
    ['livetv', t('prefs.home.sections.liveTv')],
    ['nextup', t('prefs.home.sections.nextUp')],
    ['latestmedia', t('prefs.home.sections.latestMedia')],
    ['none', t('common.none')],
];
const DEFAULTS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'resumebook', 'livetv', 'nextup', 'latestmedia'];

const common = (): [string, string][] => [['suggestions', t('prefs.home.landing.suggestions')], ['favorites', t('prefs.home.landing.favorites')]];
const LANDING: Record<string, () => [string, string][]> = {
    movies: () => [['', t('prefs.home.landing.movies')], ...common(), ['collections', t('prefs.home.landing.collections')], ['genres', t('prefs.home.landing.genres')]],
    tvshows: () => [['', t('prefs.home.landing.tvshows')], ...common(), ['genres', t('prefs.home.landing.genres')]],
    music: () => [['', t('prefs.home.landing.music')], ...common(), ['playlists', t('prefs.home.landing.playlists')], ['genres', t('prefs.home.landing.genres')]],
};
const landing = (view: View): [string, string][] => (LANDING[view.CollectionType ?? ''] ?? (() => [['', t('prefs.options.default')]]))();

const fieldsFor = (views: View[]): Field[] => [
    { key: 'HidePlayedInLatest', where: 'user', type: 'check', label: t('prefs.home.hidePlayed'), def: true },
    { key: 'MyMediaExcludes', where: 'user', type: 'hidden' },
    { key: 'OrderedViews', where: 'user', type: 'hidden' },
    ...DEFAULTS.map((def, i): Field => ({
        key: `homesection${i}`, where: 'display', type: 'select', label: t('prefs.home.homeSection', { n: i + 1 }), options: SECTIONS(), def, heading: i === 0 ? t('prefs.home.headings.sections') : undefined,
    })),
    ...views.map((v, i): Field => ({
        key: `landing-${v.Id}`, where: 'display', type: 'select', label: v.Name, options: landing(v), heading: i === 0 ? t('prefs.home.headings.landing') : undefined,
    })),
];

/** The libraries in the user's saved order, the unknown ones last. */
const sorted = (views: View[], order: string[]) => {
    const rank = (v: View) => (order.includes(v.Id) ? order.indexOf(v.Id) : order.length);
    return [...views].sort((a, b) => rank(a) - rank(b));
};

function Libraries(props: { views: View[]; state: State }) {
    const order = () => sorted(props.views, props.state.get('OrderedViews') ?? []);
    const excludes = (): string[] => props.state.get('MyMediaExcludes') ?? [];
    const move = (index: number, by: number) => {
        const ids = order().map((v) => v.Id);
        ids.splice(index + by, 0, ...ids.splice(index, 1));
        props.state.set('OrderedViews', ids);
    };
    return (
        <>
            <h2 class="text-xl font-semibold">{t('prefs.home.libraries')}</h2>
            <ul class="stack">
                <For each={order()}>
                    {(view, i) => (
                        <li class="flex items-center space-x-2">
                            <div class="flex-1">
                                <CheckField label={t('prefs.home.hideLibrary', { name: view.Name ?? '' })} checked={excludes().includes(view.Id)} onChange={(v) => props.state.set('MyMediaExcludes', v ? [...excludes(), view.Id] : excludes().filter((x) => x !== view.Id))} />
                            </div>
                            <button type="button" class="icon" data-nav aria-label={t('prefs.home.up')} disabled={i() === 0} onClick={() => move(i(), -1)}>
                                <Icon name="arrow_upward" />
                            </button>
                            <button type="button" class="icon" data-nav aria-label={t('prefs.home.down')} disabled={i() === props.views.length - 1} onClick={() => move(i(), 1)}>
                                <Icon name="arrow_downward" />
                            </button>
                        </li>
                    )}
                </For>
            </ul>
        </>
    );
}

/** Home sections, per-library default view, and the order and visibility of « Mes médias ». */
export default function HomeSections() {
    const [res] = createResource(() => Items_userViews());
    return (
        <Loaded res={res}>
            {(views) => <FieldsForm fields={fieldsFor(views.Items)} after={(state) => <Libraries views={views.Items} state={state} />} />}
        </Loaded>
    );
}
