import { createResource, For } from 'solid-js';
import { Browse_filters } from '../../../api/apis/Browse';
import { FLAGS, fail, go } from './state';
import { t } from '../../../lib/i18n';

const named = (items: [string, string][]): [string, string][] => items.map(([key, label]) => [key, t(label)]);

const FEATURES: [string, string][] = [
    ['HasSubtitles', 'library.filters.subtitles'],
    ['HasTrailer', 'library.filters.trailer'],
    ['HasSpecialFeature', 'library.filters.bonus'],
    ['HasThemeSong', 'library.filters.themeSong'],
    ['HasThemeVideo', 'library.filters.themeVideo'],
];
const VIDEO_TYPES: [string, string][] = [
    ['IsSD', 'SD'],
    ['IsHD', 'HD'],
    ['Is4K', '4K'],
    ['Is3D', '3D'],
];
const STATUS: [string, string][] = [
    ['Continuing', 'library.filters.continuing'],
    ['Ended', 'library.filters.ended'],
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

const options = (parent: string, types?: string) =>
    createResource(() => Browse_filters({ query: { parentId: parent, includeItemTypes: types } }).catch((e) => (fail(e), undefined)))[0];
const pairs = (l?: string[]): [string, string][] => (l ?? []).map((v) => [v, v]);

/** How many genres are ticked, for the toolbar's genre button. */
export const genreCount = (p: URLSearchParams) => split(p, 'genres', '|').length;

/** The genres alone, several at once: the toolbar's own list on movies and shows. */
export function Genres(props: { parent: string; types?: string; p: URLSearchParams }) {
    const opts = options(props.parent, props.types);
    return <Group title={t('library.filters.genres')} param="genres" sep="|" items={pairs(opts()?.Genres)} p={props.p} />;
}

/** The filter popover: status, features, video type, genres (unless the toolbar has them), ratings, tags, years. */
export default function Filters(props: { parent: string; types?: string; p: URLSearchParams; noGenres?: boolean }) {
    const opts = options(props.parent, props.types);
    return (
        <>
            <Group title={t('library.filters.status')} param="filters" items={named(FLAGS)} p={props.p} />
            {!['Audio', 'MusicAlbum', 'MusicArtist', 'Playlist', 'BoxSet'].includes(props.types ?? '') && (
                <>
                    <Group title={t('library.filters.features')} param="features" items={named(FEATURES)} p={props.p} />
                    <Group title={t('library.filters.videoType')} param="features" items={VIDEO_TYPES} p={props.p} />
                </>
            )}
            {props.types === 'Series' && <Group title={t('library.filters.seriesStatus')} param="features" items={named(STATUS)} p={props.p} />}
            {!props.noGenres && <Group title={t('library.filters.genres')} param="genres" sep="|" items={pairs(opts()?.Genres)} p={props.p} />}
            <Group title={t('library.filters.ratings')} param="ratings" sep="|" items={pairs(opts()?.OfficialRatings)} p={props.p} />
            <Group title={t('library.filters.tags')} param="tags" sep="|" items={pairs(opts()?.Tags)} p={props.p} />
            <Group title={t('library.filters.years')} param="years" items={(opts()?.Years ?? []).map((y) => [String(y), String(y)])} p={props.p} />
        </>
    );
}
