import { Link } from '../../../lib/inertia';
import { makeEventListener } from '@solid-primitives/event-listener';
import { createEffect, createResource, createSignal, For, lazy, onCleanup, Show } from 'solid-js';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { formatRuntime, isItem, yearLine, type Entry } from '../../../lib/items';
import type { View } from '../../../api/types.gen';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import { localPref } from '../../../lib/prefs';
import { t } from '../../../lib/i18n';
import Card from '../../molecules/Card';
import Icon from '../../atoms/Icon';
import Skeleton from '../../atoms/Skeleton';
import ListRow from '../../molecules/ListRow';
import Filters, { Genres, filterQuery, filtersActive, genreCount } from './Filters';
import { mountSelectionBar, onRefresh, start } from './selectionStore';
import { PAGE_SIZE, SORTS, fetchItems, go } from './state';
const ViewSettingsButton = lazy(() => import('./ViewSettings'));
import { cardLook, loadSettings, saveSettings, viewKey, viewTab } from './viewSettings';
import type { CardLook, ViewSettings } from './viewSettings';
import '../../../platform/playLink';

const LETTERS = ['#', ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'];
// The letter a name files under, as NameStartsWith matches it; anything before A is '#'.
const initial = (name: string) => {
    // SortName is lowercase: the server compares it with 'a' for '#'.
    const c = name.normalize('NFD').charAt(0).toLowerCase();
    return c >= 'a' && c <= 'z' ? c.toUpperCase() : c < 'a' ? '#' : '';
};
const GRID = 'grid grid-cols-3 gap-x-2 gap-y-4 md:gap-x-2.5 [&>*]:!w-full [&>*]:[content-visibility:auto] [&>*]:[contain-intrinsic-size:auto_20rem]';
// Whole class names: UnoCSS only generates the classes it finds literally in the source.
const COLUMNS: Record<CardLook['shape'], string> = {
    portrait: 'md:grid-cols-[repeat(auto-fill,minmax(var(--card-portrait),1fr))]',
    backdrop: 'md:grid-cols-[repeat(auto-fill,minmax(var(--card-backdrop),1fr))]',
    square: 'md:grid-cols-[repeat(auto-fill,minmax(var(--card-square),1fr))]',
    banner: 'md:grid-cols-[repeat(auto-fill,minmax(18rem,1fr))]',
};
const str = (v: unknown): string | undefined => (typeof v === 'string' ? v : undefined);

/** The main grid of a library tab: toolbar, paged cards or list, and the alphabet. */
export default function Browse(props: {
    view: View;
    params: () => URLSearchParams;
    types?: string;
    favorite?: boolean;
    defaultView?: string;
    recursive?: boolean;
    sorts?: [string, string][];
}) {
    const p = () => props.params();
    const page = () => Number(p().get('page') ?? 1);
    const letter = () => p().get('letter') ?? undefined;
    const [menu, setMenu] = createSignal<'sort' | 'filter' | 'genres' | null>(null);
    // Closing listeners exist only while a menu is open: Escape, or a press outside that menu's own box.
    createEffect(() => {
        const open = menu();
        if (!open) return;
        makeEventListener(document, 'mousedown', (e: MouseEvent) => {
            if (!(e.target as Element).closest(`[data-menu=${open}]`)) setMenu(null);
        });
        makeEventListener(document, 'keydown', (e: KeyboardEvent) => {
            if (e.key === 'Escape') setMenu(null);
        });
    });
    // All movies and all shows put their genres in view, as a list where several can be ticked.
    const withGenres = () => props.types === 'Movie' || props.types === 'Series';
    mountSelectionBar();
    const tab = viewTab({ types: props.types, favorite: props.favorite });
    const saved = localPref(viewKey(tab, props.view.Id), 'null') !== 'null';
    // The tab's default view applies only until the user saves a choice for this library.
    const preset: Partial<ViewSettings> = props.defaultView === 'list' ? { ViewMode: 'list' } : props.defaultView === 'thumb' ? { ImageType: 'Thumb' } : {};
    const [settings, setSettings] = createSignal<ViewSettings>({ ...loadSettings(tab, props.view.Id), ...(saved ? {} : preset) });
    const look = () => cardLook(settings(), tab);
    const lines = (entry: Entry) => {
        const item = isItem(entry) ? entry : undefined;
        const artists = item?.Artists;
        return tab === 'songs' ? [entry.Name, Array.isArray(artists) ? artists.join(', ') : str(item?.AlbumArtist), str(item?.Album)]
        : tab === 'episodes' ? [str(item?.SeriesName), entry.Name]
        : [entry.Name, yearLine(entry)];
    };

    const query = () => ({
        parentId: props.view.Id,
        recursive: props.recursive ?? true,
        includeItemTypes: props.types,
        fields: FIELDS,
        ...IMAGE_QUERY,
        enableImageTypes: 'Primary,Backdrop,Thumb,Logo,Banner',
        sortBy: p().get('sort') ?? 'SortName',
        sortOrder: p().get('order') ?? 'Ascending',
        startIndex: (page() - 1) * PAGE_SIZE,
        limit: PAGE_SIZE,
        ...filterQuery(p(), props.favorite),
        nameStartsWith: letter() && letter() !== '#' ? letter() : undefined,
        nameLessThan: letter() === '#' ? 'A' : undefined,
    });
    const [res, { refetch }] = createResource(query, (q) => fetchItems(Items_indexUsersByUserId({ path: { userId: userId() }, query: q })));
    // The alphabet offers only the letters some item starts with: one light query over the same filters, names only.
    const [initials] = createResource(
        // A string source: paging or picking a letter leaves it equal, so it does not fetch again.
        () => JSON.stringify({ ...query(), startIndex: undefined, limit: undefined, nameStartsWith: undefined, nameLessThan: undefined, fields: 'SortName', enableImages: false, enableUserData: false }),
        async (q) => {
            const all = await fetchItems(Items_indexUsersByUserId({ path: { userId: userId() }, query: JSON.parse(q) }));
            return new Set(all.Items.map((i) => initial(('SortName' in i && i.SortName) || i.Name || '')));
        },
    );
    onCleanup(onRefresh(() => void refetch()));
    const data = () => res() ?? { Items: [], TotalRecordCount: 0, StartIndex: 0 };
    const from = () => (data().Items.length ? (page() - 1) * PAGE_SIZE + 1 : 0);
    const to = () => (page() - 1) * PAGE_SIZE + data().Items.length;
    const order = () => p().get('order') ?? 'Ascending';
    const loading = () => res.loading && res.latest === undefined;

    return (
        <>
            <div class="mb-3 flex flex-wrap items-center -ml-1 *:ml-1 text-sm">
                <Show when={!loading()}>
                    <span class="mb-1 mr-2 text-soft">
                        {t('library.browse.range', { from: from(), to: to(), total: data().TotalRecordCount })}
                    </span>
                </Show>
                <button type="button" class="icon h-9 w-9 mb-1" data-nav aria-label={t('common.previous')} disabled={page() <= 1} onClick={() => go({ page: String(page() - 1) })}>
                    <Icon name="chevron_left" />
                </button>
                <button type="button" class="icon h-9 w-9 mb-1" data-nav aria-label={t('common.next')} disabled={to() >= data().TotalRecordCount} onClick={() => go({ page: String(page() + 1) })}>
                    <Icon name="chevron_right" />
                </button>
                <Show when={data().Items[0]}>
                    {(first) => (
                        <Link href={`/web/items/${first().Id}/play`} data-queue={data().Items.map((i) => i.Id).join(',')} data-queue-query={JSON.stringify({ ...query(), fields: undefined, startIndex: undefined, limit: 300 })} class="btn primary mb-1 ml-2" data-nav aria-label={t('library.browse.playAll')}>
                            <Icon name="play_arrow" size={20} />
                            <span class="max-md:hidden">{t('library.browse.playAll')}</span>
                        </Link>
                    )}
                </Show>
                <button type="button" class="icon h-9 w-9" data-nav aria-label={t('library.browse.shuffle')} onClick={() => go({ sort: 'Random', page: null })}>
                    <Icon name="shuffle" />
                </button>
                <div class="ml-auto flex items-center space-x-1">
                    {withGenres() && (
                        <div class="relative" data-menu="genres">
                            <button type="button" class="btn h-9" data-nav aria-expanded={menu() === 'genres'} onClick={() => setMenu(menu() === 'genres' ? null : 'genres')}>
                                <Icon name="theater_comedy" size={20} class={genreCount(p()) ? 'text-accent' : ''} />
                                <span>{genreCount(p()) ? t('library.browse.genresCount', { count: genreCount(p()) }) : t('library.filters.genres')}</span>
                            </button>
                            {menu() === 'genres' && (
                                <div class="popover absolute right-0 top-full z-30 mt-1 max-h-96 w-64 overflow-y-auto">
                                    <Genres parent={props.view.Id} types={props.types} p={p()} />
                                </div>
                            )}
                        </div>
                    )}
                    <div class="relative" data-menu="sort">
                        <button type="button" class="icon h-9 w-9" data-nav aria-label={t('library.browse.sort')} aria-expanded={menu() === 'sort'} onClick={() => setMenu(menu() === 'sort' ? null : 'sort')}>
                            <Icon name="sort_by_alpha" />
                        </button>
                        {menu() === 'sort' && (
                            <div class="popover absolute right-0 top-full z-30 mt-1 max-h-96 w-64 overflow-y-auto">
                                <For each={(props.sorts ?? SORTS).map(([key, label]): [string, string] => [key, t(label)])}>
                                    {([key, label]) => (
                                        <button type="button" class="menu-item" data-nav aria-pressed={(p().get('sort') ?? 'SortName') === key} onClick={() => go({ sort: key, page: null })}>
                                            {label}
                                        </button>
                                    )}
                                </For>
                                <button type="button" class="menu-item" data-nav onClick={() => go({ order: order() === 'Ascending' ? 'Descending' : 'Ascending', page: null })}>
                                    {t(order() === 'Ascending' ? 'library.sort.ascending' : 'library.sort.descending')}
                                </button>
                            </div>
                        )}
                    </div>
                    <div class="relative" data-menu="filter">
                        <button type="button" class="icon h-9 w-9" data-nav aria-label={t('library.browse.filters')} aria-expanded={menu() === 'filter'} onClick={() => setMenu(menu() === 'filter' ? null : 'filter')}>
                            <Icon name="filter_list" class={filtersActive(p()) ? 'text-accent' : ''} />
                        </button>
                        {menu() === 'filter' && (
                            <div class="popover absolute right-0 top-full z-30 mt-1 max-h-96 w-64 overflow-y-auto">
                                <Filters parent={props.view.Id} types={props.types} p={p()} noGenres={withGenres()} />
                            </div>
                        )}
                    </div>
                    <ViewSettingsButton
                        tab={tab}
                        settings={settings()}
                        onChange={(next) => {
                            saveSettings(tab, props.view.Id, next);
                            setSettings(next);
                        }}
                    />
                </div>
            </div>
            <div class="flex space-x-4">
                <div class="min-w-0 flex-1">
                    {loading() ? (
                        <div class={`${GRID} ${COLUMNS[look().shape]}`}>
                            {Array.from({ length: 12 }, () => <Skeleton shape={look().shape} />)}
                        </div>
                    ) : !data().Items.length ? (
                        <p class="empty">{t('library.browse.empty')}</p>
                    ) : settings().ViewMode === 'list' ? (
                        <ul class="flex flex-col">
                            <For each={data().Items}>
                                {(item) => (
                                    <li>
                                        <ListRow item={item} image="small" lines={lines(item)} side={[formatRuntime((isItem(item) ? item.RunTimeTicks : null) ?? 0)]} menu={{ inList: true, siblings: data().Items, onSelect: () => start(item) }} />
                                    </li>
                                )}
                            </For>
                        </ul>
                    ) : (
                        <div class={`${GRID} ${COLUMNS[look().shape]}`} data-row>
                            <For each={data().Items}>{(item) => <Card item={item} look={look()} menu={{ inList: true, siblings: data().Items }} />}</For>
                        </div>
                    )}
                </div>
                <nav class="hidden flex-col items-center text-xs md:flex" aria-label={t('library.browse.alphabet')}>
                    <For each={LETTERS.filter((l) => l === letter() || initials()?.has(l))}>
                        {(l) => (
                            <button type="button" class="nav-link px-1 leading-4" data-nav aria-current={letter() === l} onClick={() => go({ letter: letter() === l ? null : l, page: null })}>
                                {l}
                            </button>
                        )}
                    </For>
                </nav>
            </div>
        </>
    );
}
