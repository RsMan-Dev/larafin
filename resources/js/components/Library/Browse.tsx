import { Link } from 'inertia-adapter-solid';
import { createResource, createSignal, For, Show } from 'solid-js';
import { api, FIELDS, IMAGE_QUERY, formatRuntime, itemHref, userId, yearLine } from '../../api';
import type { BaseItem } from '../../types';
import Card from '../Card';
import Icon from '../Icon';
import { FLAGS, PAGE_SIZE, SORTS, fail, fetchItems, go, list } from './state';

const LETTERS = ['#', ...'ABCDEFGHIJKLMNOPQRSTUVWXYZ'];
const VIEWS: [string, string, string][] = [
    ['poster', 'Affiche', 'grid_view'],
    ['thumb', 'Vignette', 'crop_landscape'],
    ['list', 'Liste', 'view_list'],
];
const button = 'focusable grid h-9 w-9 shrink-0 place-items-center rounded-full text-soft hover:bg-white/10 disabled:opacity-40';
const panel = 'absolute right-0 top-full z-30 mt-1 max-h-96 w-64 overflow-y-auto rounded-lg bg-panel p-2 shadow-xl';
const option = 'focusable flex w-full items-center space-x-2 rounded px-3 py-2 text-left text-sm hover:bg-white/10';
const GRID = 'grid grid-cols-3 gap-x-2 gap-y-4 md:gap-x-[0.6rem] [&>*]:!w-full';

/** The main grid of a library tab: toolbar, paged cards or list, and the alphabet. */
export default function Browse(props: {
    view: BaseItem;
    params: () => URLSearchParams;
    types?: string;
    favorite?: boolean;
    defaultView?: string;
}) {
    const p = () => props.params();
    const mode = () => p().get('view') ?? props.defaultView ?? 'poster';
    const page = () => Number(p().get('page') ?? 1);
    const letter = () => p().get('letter') ?? undefined;
    const flags = () => p().get('filters')?.split(',').filter(Boolean) ?? [];
    const genres = () => p().get('genres')?.split('|').filter(Boolean) ?? [];
    const years = () => p().get('years')?.split(',').filter(Boolean) ?? [];
    const [menu, setMenu] = createSignal<'sort' | 'filter' | null>(null);
    const toggle = (list: string[], value: string) => (list.includes(value) ? list.filter((v) => v !== value) : [...list, value]);

    const query = () => ({
        ParentId: props.view.Id,
        Recursive: true,
        IncludeItemTypes: props.types,
        Fields: FIELDS,
        ...IMAGE_QUERY,
        SortBy: p().get('sort') ?? 'SortName',
        SortOrder: p().get('order') ?? 'Ascending',
        StartIndex: (page() - 1) * PAGE_SIZE,
        Limit: PAGE_SIZE,
        Filters: [props.favorite ? 'IsFavorite' : '', ...flags()].filter(Boolean).join(',') || undefined,
        Genres: p().get('genres') ?? undefined,
        Years: p().get('years') ?? undefined,
        NameStartsWith: letter() && letter() !== '#' ? letter() : undefined,
        NameLessThan: letter() === '#' ? 'A' : undefined,
    });
    const [res] = createResource(query, (q) => fetchItems(`/Users/${userId()}/Items`, q));
    const data = () => res() ?? { Items: [], TotalRecordCount: 0 };
    const from = () => (data().Items.length ? (page() - 1) * PAGE_SIZE + 1 : 0);
    const to = () => (page() - 1) * PAGE_SIZE + data().Items.length;
    const order = () => p().get('order') ?? 'Ascending';

    // Genres and years of the library, loaded only when the filter menu opens.
    const [options] = createResource(
        () => menu() === 'filter' && props.view.Id,
        (id) =>
            Promise.all([
                list('/Genres', { ParentId: id }),
                api<{ Years: number[] }>('/Items/Filters', { query: { ParentId: id } }).then(
                    (r) => r.Years ?? [],
                    (e) => (fail(e), []),
                ),
            ]),
    );

    return (
        <>
            <div class="mb-3 flex flex-wrap items-center -ml-1 *:ml-1 text-sm">
                <span class="mb-1 mr-2 text-soft">
                    {from()}-{to()} de {data().TotalRecordCount}
                </span>
                <button type="button" class={`${button} mb-1`} data-nav aria-label="Précédent" disabled={page() <= 1} onClick={() => go({ page: String(page() - 1) })}>
                    <Icon name="chevron_left" />
                </button>
                <button type="button" class={`${button} mb-1`} data-nav aria-label="Suivant" disabled={to() >= data().TotalRecordCount} onClick={() => go({ page: String(page() + 1) })}>
                    <Icon name="chevron_right" />
                </button>
                {/* shortcut: queues the page shown, where Jellyfin queues the whole library; fetch the rest if asked. */}
                <Show when={data().Items[0]}>
                    {(first) => (
                        <Link href={`/web/items/${first().Id}/play`} data-queue={data().Items.map((i) => i.Id).join(',')} class="focusable mb-1 ml-2 flex items-center space-x-2 rounded-full bg-accent px-3 py-1.5 font-medium text-white" data-nav aria-label="Lire tout">
                            <Icon name="play_arrow" size={20} />
                            <span class="max-md:hidden">Lire tout</span>
                        </Link>
                    )}
                </Show>
                <button type="button" class={button} data-nav aria-label="Aléatoire" onClick={() => go({ sort: 'Random', page: null })}>
                    <Icon name="shuffle" />
                </button>
                <div class="ml-auto flex items-center space-x-1">
                    <div class="relative">
                        <button type="button" class={button} data-nav aria-label="Trier" aria-expanded={menu() === 'sort'} onClick={() => setMenu(menu() === 'sort' ? null : 'sort')}>
                            <Icon name="sort_by_alpha" />
                        </button>
                        <Show when={menu() === 'sort'}>
                            <div class={panel}>
                                <For each={SORTS}>
                                    {([key, label]) => (
                                        <button type="button" class={option} data-nav aria-pressed={(p().get('sort') ?? 'SortName') === key} onClick={() => go({ sort: key, page: null })}>
                                            {label}
                                        </button>
                                    )}
                                </For>
                                <button type="button" class={option} data-nav onClick={() => go({ order: order() === 'Ascending' ? 'Descending' : 'Ascending', page: null })}>
                                    {order() === 'Ascending' ? 'Croissant' : 'Décroissant'}
                                </button>
                            </div>
                        </Show>
                    </div>
                    <div class="relative">
                        <button type="button" class={button} data-nav aria-label="Filtres" aria-expanded={menu() === 'filter'} onClick={() => setMenu(menu() === 'filter' ? null : 'filter')}>
                            <Icon name="filter_list" />
                        </button>
                        <Show when={menu() === 'filter'}>
                            <div class={panel}>
                                <For each={FLAGS}>
                                    {([key, label]) => (
                                        <label class={option}>
                                            <input type="checkbox" class="focusable" data-nav checked={flags().includes(key)} onChange={() => go({ filters: toggle(flags(), key).join(',') || null, page: null })} />
                                            {label}
                                        </label>
                                    )}
                                </For>
                                <For each={options()?.[0] ?? []}>
                                    {(genre) => (
                                        <label class={option}>
                                            <input type="checkbox" class="focusable" data-nav checked={genres().includes(genre.Name)} onChange={() => go({ genres: toggle(genres(), genre.Name).join('|') || null, page: null })} />
                                            {genre.Name}
                                        </label>
                                    )}
                                </For>
                                <For each={options()?.[1] ?? []}>
                                    {(year) => (
                                        <label class={option}>
                                            <input type="checkbox" class="focusable" data-nav checked={years().includes(String(year))} onChange={() => go({ years: toggle(years(), String(year)).join(',') || null, page: null })} />
                                            {year}
                                        </label>
                                    )}
                                </For>
                            </div>
                        </Show>
                    </div>
                    <For each={VIEWS}>
                        {([key, label, icon]) => (
                            <button type="button" class={button} data-nav aria-label={label} aria-pressed={mode() === key} onClick={() => go({ view: key, page: null })}>
                                <Icon name={icon} />
                            </button>
                        )}
                    </For>
                </div>
            </div>
            <div class="flex space-x-4">
                <div class="min-w-0 flex-1">
                    <Show
                        when={mode() === 'list'}
                        fallback={
                            <div class={mode() === 'thumb' ? `${GRID} md:grid-cols-[repeat(auto-fill,minmax(var(--card-backdrop),1fr))]` : `${GRID} md:grid-cols-[repeat(auto-fill,minmax(var(--card-portrait),1fr))]`}>
                                <For each={data().Items}>{(item) => <Card item={item} shape={mode() === 'thumb' ? 'backdrop' : 'portrait'} />}</For>
                            </div>
                        }
                    >
                        <ul class="flex flex-col">
                            <For each={data().Items}>
                                {(item) => (
                                    <li>
                                        <Link href={itemHref(item)} class="focusable flex items-center space-x-4 rounded-lg px-3 py-2 text-sm hover:bg-white/5" data-nav>
                                            <span class="min-w-0 flex-1 truncate">{item.Name}</span>
                                            <span class="hidden text-muted md:block">{yearLine(item)}</span>
                                            <span class="w-20 text-right text-muted">{formatRuntime(item.RunTimeTicks)}</span>
                                        </Link>
                                    </li>
                                )}
                            </For>
                        </ul>
                    </Show>
                </div>
                <nav class="hidden flex-col items-center text-xs md:flex" aria-label="Alphabet">
                    <For each={LETTERS}>
                        {(l) => (
                            <button type="button" class={`focusable px-1 leading-4 ${letter() === l ? 'text-accent' : 'text-muted'}`} data-nav aria-current={letter() === l} onClick={() => go({ letter: letter() === l ? null : l, page: null })}>
                                {l}
                            </button>
                        )}
                    </For>
                </nav>
            </div>
        </>
    );
}
