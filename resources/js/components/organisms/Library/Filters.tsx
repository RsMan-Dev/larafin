import { createResource, For } from 'solid-js';
import { Browse_filters } from '../../../api/apis/Browse';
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
        filters: [favorite ? 'IsFavorite' : '', ...split(p, 'filters')].filter(Boolean).join(',') || undefined,
        genres: p.get('genres') ?? undefined,
        years: p.get('years') ?? undefined,
        officialRatings: p.get('ratings') ?? undefined,
        tags: p.get('tags') ?? undefined,
        seriesStatus: split(p, 'features').filter((f) => f === 'Continuing' || f === 'Ended').join(',') || undefined,
        hasSubtitles: has('HasSubtitles'),
        hasTrailer: has('HasTrailer'),
        hasSpecialFeature: has('HasSpecialFeature'),
        hasThemeSong: has('HasThemeSong'),
        hasThemeVideo: has('HasThemeVideo'),
        isHD: hd,
        is4K: has('Is4K'),
        is3D: has('Is3D'),
    };
}

/** True when any filter is active, to highlight the toolbar button. */
export const filtersActive = (p: URLSearchParams) =>
    ['filters', 'features', 'genres', 'years', 'ratings', 'tags'].some((k) => p.get(k));

function Group(props: { title: string; param: string; sep?: string; items: [string, string][]; p: URLSearchParams }) {
    const sep = props.sep ?? ',';
    const current = () => split(props.p, props.param, sep);
    return (
        <>
            {
        props.items.length > 0 && (
            <section>
                <h3 class="label px-3 pt-2 pb-1">{props.title}</h3>
                <ul>
                    <For each={props.items}>
                        {([key, label]) => (
                            <li>
                                <label class="menu-item">
                                    <input
                                        type="checkbox"
                                        class="focusable"
                                        data-nav
                                        checked={current().includes(key)}
                                        onChange={() => {
                                            const c = current();
                                            go({ [props.param]: (c.includes(key) ? c.filter((x) => x !== key) : [...c, key]).join(sep) || null, page: null });
                                        }}
                                    />
                                    <span>{label}</span>
                                </label>
                            </li>
                        )}
                    </For>
                </ul>
            </section>
        )
            }
        </>
    );
}

/** The filter popover: status, features, video type, genres, ratings, tags, years. */
export default function Filters(props: { parent: string; types?: string; p: URLSearchParams }) {
    const [opts] = createResource(() =>
        Browse_filters({ query: { parentId: props.parent, includeItemTypes: props.types } }).catch((e) => (fail(e), undefined)),
    );
    const pairs = (l?: string[]): [string, string][] => (l ?? []).map((v) => [v, v]);
    return (
        <>
            <Group title="Statut" param="filters" items={FLAGS} p={props.p} />
            {!['Audio', 'MusicAlbum', 'MusicArtist', 'Playlist', 'BoxSet'].includes(props.types ?? '') && (
                <>
                    <Group title="Fonctionnalités" param="features" items={FEATURES} p={props.p} />
                    <Group title="Type de vidéo" param="features" items={VIDEO_TYPES} p={props.p} />
                </>
            )}
            {props.types === 'Series' && <Group title="Statut de la série" param="features" items={STATUS} p={props.p} />}
            <Group title="Genres" param="genres" sep="|" items={pairs(opts()?.Genres)} p={props.p} />
            <Group title="Classification" param="ratings" sep="|" items={pairs(opts()?.OfficialRatings)} p={props.p} />
            <Group title="Étiquettes" param="tags" sep="|" items={pairs(opts()?.Tags)} p={props.p} />
            <Group title="Années" param="years" items={(opts()?.Years ?? []).map((y) => [String(y), String(y)])} p={props.p} />
        </>
    );
}
