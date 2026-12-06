import { createResource, For, Show } from 'solid-js';
import { api } from '../../../lib/api';
import { FLAGS, fail, go } from './state';

const FEATURES: [string, string][] = [
    ['HasSubtitles', 'Sous-titres'],
    ['HasTrailer', 'Bande-annonce'],
    ['HasSpecialFeature', 'Bonus'],
    ['HasThemeSong', 'Chanson thème'],
    ['HasThemeVideo', 'Vidéo thème'],
];
const VIDEO_TYPES: [string, string][] = [
    ['IsSD', 'SD'],
    ['IsHD', 'HD'],
    ['Is4K', '4K'],
    ['Is3D', '3D'],
];
const STATUS: [string, string][] = [
    ['Continuing', 'En cours'],
    ['Ended', 'Terminée'],
];


const split = (p: URLSearchParams, key: string, sep = ',') => p.get(key)?.split(sep).filter(Boolean) ?? [];

/** The Items query fragment for the filter state kept in the URL. */
export function filterQuery(p: URLSearchParams, favorite?: boolean) {
    const features = split(p, 'features');
    const has = (k: string) => (features.includes(k) ? true : undefined);
    const hd = features.includes('IsHD') ? true : features.includes('IsSD') ? false : undefined;
    return {
        Filters: [favorite ? 'IsFavorite' : '', ...split(p, 'filters')].filter(Boolean).join(',') || undefined,
        Genres: p.get('genres') ?? undefined,
        Years: p.get('years') ?? undefined,
        OfficialRatings: p.get('ratings') ?? undefined,
        Tags: p.get('tags') ?? undefined,
        SeriesStatus: split(p, 'features').filter((f) => f === 'Continuing' || f === 'Ended').join(',') || undefined,
        HasSubtitles: has('HasSubtitles'),
        HasTrailer: has('HasTrailer'),
        HasSpecialFeature: has('HasSpecialFeature'),
        HasThemeSong: has('HasThemeSong'),
        HasThemeVideo: has('HasThemeVideo'),
        IsHD: hd,
        Is4K: has('Is4K'),
        Is3D: has('Is3D'),
    };
}

/** True when any filter is active, to highlight the toolbar button. */
export const filtersActive = (p: URLSearchParams) =>
    ['filters', 'features', 'genres', 'years', 'ratings', 'tags'].some((k) => p.get(k));

function Group(props: { title: string; param: string; sep?: string; items: [string, string][]; p: URLSearchParams }) {
    const sep = props.sep ?? ',';
    const current = () => split(props.p, props.param, sep);
    const toggle = (v: string) => {
        const c = current();
        go({ [props.param]: (c.includes(v) ? c.filter((x) => x !== v) : [...c, v]).join(sep) || null, page: null });
    };
    return (
        <Show when={props.items.length}>
            <section>
                <h3 class="label px-3 pt-2 pb-1">{props.title}</h3>
                <ul>
                    <For each={props.items}>
                        {([key, label]) => (
                            <li>
                                <label class="menu-item">
                                    <input type="checkbox" class="focusable" data-nav checked={current().includes(key)} onChange={() => toggle(key)} />
                                    <span>{label}</span>
                                </label>
                            </li>
                        )}
                    </For>
                </ul>
            </section>
        </Show>
    );
}

type Options = { Genres?: string[]; Tags?: string[]; OfficialRatings?: string[]; Years?: number[] };

/** The filter popover: status, features, video type, genres, ratings, tags, years. */
export default function Filters(props: { parent: string; types?: string; p: URLSearchParams }) {
    const [opts] = createResource(() =>
        api<Options>('/Items/Filters', { query: { ParentId: props.parent, IncludeItemTypes: props.types } }).catch((e) => (fail(e), {} as Options)),
    );
    const pairs = (l?: string[]): [string, string][] => (l ?? []).map((v) => [v, v]);
    const isVideo = () => !['Audio', 'MusicAlbum', 'MusicArtist', 'Playlist', 'BoxSet'].includes(props.types ?? '');
    return (
        <>
            <Group title="Statut" param="filters" items={FLAGS} p={props.p} />
            <Show when={isVideo()}>
                <Group title="Fonctionnalités" param="features" items={FEATURES} p={props.p} />
                <Group title="Type de vidéo" param="features" items={VIDEO_TYPES} p={props.p} />
            </Show>
            <Show when={props.types === 'Series'}>
                <Group title="Statut de la série" param="features" items={STATUS} p={props.p} />
            </Show>
            <Group title="Genres" param="genres" sep="|" items={pairs(opts()?.Genres)} p={props.p} />
            <Group title="Classification" param="ratings" sep="|" items={pairs(opts()?.OfficialRatings)} p={props.p} />
            <Group title="Étiquettes" param="tags" sep="|" items={pairs(opts()?.Tags)} p={props.p} />
            <Group title="Années" param="years" items={(opts()?.Years ?? []).map((y) => [String(y), String(y)])} p={props.p} />
        </>
    );
}
