import { For, createResource } from 'solid-js';
import { api, userId } from '../../../lib/api';
import type { BaseItem, ItemsResult } from '../../../types';
import Icon from '../../atoms/Icon';
import { Loaded } from './common';
import CheckField from '../../molecules/CheckField';
import { FieldsForm } from './fields';
import type { Field, State } from './fields';

const SECTIONS: [string, string][] = [
    ['smallLibraryTiles', 'Mes médias'],
    ['resume', 'Continuer de regarder'],
    ['resumeaudio', "Reprendre l'écoute"],
    ['resumebook', 'Reprendre la lecture'],
    ['livetv', 'TV en direct'],
    ['nextup', 'À suivre'],
    ['latestmedia', 'Médias récemment ajoutés'],
    ['none', 'Aucun'],
];
const DEFAULTS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'resumebook', 'livetv', 'nextup', 'latestmedia'];

const common: [string, string][] = [['suggestions', 'Suggestions'], ['favorites', 'Favoris']];
const LANDING: Record<string, [string, string][]> = {
    movies: [['', 'Films'], ...common, ['collections', 'Collections'], ['genres', 'Genres']],
    tvshows: [['', 'Séries'], ...common, ['genres', 'Genres']],
    music: [['', 'Albums'], ...common, ['playlists', 'Listes de lecture'], ['genres', 'Genres']],
};
const landing = (view: BaseItem): [string, string][] => LANDING[view.CollectionType ?? ''] ?? [['', 'Par défaut']];

const fieldsFor = (views: BaseItem[]): Field[] => [
    { key: 'HidePlayedInLatest', where: 'user', type: 'check', label: "Masquer le contenu déjà vu dans « Ajouts récents »", def: true },
    { key: 'MyMediaExcludes', where: 'user', type: 'hidden' },
    { key: 'OrderedViews', where: 'user', type: 'hidden' },
    ...DEFAULTS.map((def, i): Field => ({
        key: `homesection${i}`, where: 'display', type: 'select', label: `Section ${i + 1} de l'accueil`, options: SECTIONS, def, heading: i === 0 ? 'Sections' : undefined,
    })),
    ...views.map((v, i): Field => ({
        key: `landing-${v.Id}`, where: 'display', type: 'select', label: v.Name, options: landing(v), heading: i === 0 ? 'Vue par défaut de chaque bibliothèque' : undefined,
    })),
];

/** The libraries in the user's saved order, the unknown ones last. */
const sorted = (views: BaseItem[], order: string[]) => {
    const rank = (v: BaseItem) => (order.includes(v.Id) ? order.indexOf(v.Id) : order.length);
    return [...views].sort((a, b) => rank(a) - rank(b));
};

function Libraries(props: { views: BaseItem[]; state: State }) {
    const order = () => sorted(props.views, props.state.get('OrderedViews') ?? []);
    const excludes = (): string[] => props.state.get('MyMediaExcludes') ?? [];
    const move = (index: number, by: number) => {
        const ids = order().map((v) => v.Id);
        ids.splice(index + by, 0, ...ids.splice(index, 1));
        props.state.set('OrderedViews', ids);
    };
    const hide = (id: string, hidden: boolean) => props.state.set('MyMediaExcludes', hidden ? [...excludes(), id] : excludes().filter((v) => v !== id));
    return (
        <>
            <h2 class="text-xl font-semibold">Mes médias : ordre et dossiers masqués</h2>
            <ul class="stack">
                <For each={order()}>
                    {(view, i) => (
                        <li class="flex items-center space-x-2">
                            <div class="flex-1">
                                <CheckField label={`Masquer ${view.Name}`} checked={excludes().includes(view.Id)} onChange={(v) => hide(view.Id, v)} />
                            </div>
                            <button type="button" class="icon" data-nav aria-label="Monter" disabled={i() === 0} onClick={() => move(i(), -1)}>
                                <Icon name="arrow_upward" />
                            </button>
                            <button type="button" class="icon" data-nav aria-label="Descendre" disabled={i() === props.views.length - 1} onClick={() => move(i(), 1)}>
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
    const [res] = createResource(() => api<ItemsResult>('/UserViews', { query: { userId: userId() } }));
    return (
        <Loaded res={res}>
            {(views) => <FieldsForm fields={fieldsFor(views.Items)} after={(state) => <Libraries views={views.Items} state={state} />} />}
        </Loaded>
    );
}
