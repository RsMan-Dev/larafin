import { For, Show, createResource, createSignal, onMount } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import { Link, router } from '../lib/inertia';
import { FIELDS, IMAGE_QUERY, userId } from '../lib/api';
import { itemHref } from '../lib/items';
import { Browse_persons } from '../api/apis/Browse';
import { Items_indexUsersByUserId } from '../api/apis/Items';
import AppShell from '../components/templates/AppShell';
import Icon from '../components/atoms/Icon';
import Skeleton from '../components/atoms/Skeleton';
import Row from '../components/molecules/Row';
import type { Entry } from '../lib/items';
import Slot from '../extensions/Slot';
import type { CardShape } from '../types';
import { t } from '../lib/i18n';

const find = (types: string) => (term: string) =>
    Items_indexUsersByUserId({
        path: { userId: userId() },
        query: {
            searchTerm: term,
            includeItemTypes: types,
            recursive: true,
            limit: 24,
            fields: FIELDS,
            ...IMAGE_QUERY,
        },
    }).then((r) => r.Items, () => []);

const ROWS: [string, CardShape, (term: string) => Promise<Entry[]>][] = [
    ['app.types.movies', 'portrait', find('Movie')],
    ['app.types.series', 'portrait', find('Series')],
    ['app.types.episodes', 'backdrop', find('Episode')],
    ['app.types.people', 'portrait', (term) => Browse_persons({ query: { searchTerm: term, limit: 24, fields: FIELDS, ...IMAGE_QUERY } }).then((r) => r.Items, () => [])],
    ['app.types.collections', 'portrait', find('BoxSet')],
    ['app.types.artists', 'square', find('MusicArtist')],
    ['app.types.albums', 'square', find('MusicAlbum')],
    ['app.types.tracks', 'square', find('Audio')],
    ['app.types.videos', 'backdrop', find('Video')],
];

const SKELETON = Array.from({ length: 6 }, (_, i): Entry => ({ Id: `${i}`, Name: '', ServerId: '', Type: 'Genre', MediaType: '', ImageBlurHashes: {} }));

/** One request per row for the debounced term; the resource drops stale answers. */
function Results(props: { term: () => string; kind: () => string }) {
    const rows = ROWS.map(([title, shape, fetch]) => ({
        title,
        shape,
        res: createResource(() => (props.kind() === '' || props.kind() === title ? props.term() || null : null), fetch)[0],
    }));
    const waiting = (r: (typeof rows)[number]) => r.res.loading && r.res.latest === undefined;
    return (
        <>
            <For each={rows}>
                {(r) => <Row title={t(r.title)} shape={r.shape} items={waiting(r) ? SKELETON : (r.res.latest ?? [])} card={waiting(r) ? () => <Skeleton shape={r.shape} nav /> : undefined} />}
            </For>
            {rows.every((r) => !r.res.loading && !r.res()?.length) && <p class="empty">{t('app.search.noResults')}</p>}
        </>
    );
}

function Suggestions() {
    const [items] = createResource(() =>
        Items_indexUsersByUserId({
            path: { userId: userId() },
            query: { sortBy: 'IsFavoriteOrLiked,Random', includeItemTypes: 'Movie,Series', recursive: true, limit: 20 },
        }).then((r) => r.Items, () => []),
    );

    return (
        <section>
            <h2 class="mb-4 text-2xl font-semibold">{t('app.search.suggestions')}</h2>
            <ul class="flex flex-col space-y-3 text-lg">
                <For each={items() ?? []}>
                    {(item) => (
                        <li>
                            <Link href={itemHref(item)} class="focusable rounded hover:text-accent" data-nav>
                                {item.Name}
                            </Link>
                        </li>
                    )}
                </For>
            </ul>
        </section>
    );
}

export default function Search(props: { q: string | null }) {
    const [input, setInput] = createSignal(props.q ?? '');
    const [term, setTerm] = createSignal((props.q ?? '').trim());
    const [kind, setKind] = createSignal('');
    const search = debounce((value: string) => {
        const q = value.trim();
        setTerm(q);
        router.get('/web/search', { q }, { preserveState: true, replace: true });
    }, 300);

    const onInput = (value: string) => {
        setInput(value);
        search(value);
    };

    let field!: HTMLInputElement;
    // autofocus only fires on a full page load, not on a client-side visit
    onMount(() => field.focus());

    return (
        <AppShell title={t('app.search.title')} back>
            <div class="relative mb-8">
                <label for="search-input" class="sr-only">{t('common.search')}</label>
                <Icon name="search" size={26} class="pointer-events-none absolute top-1/2 left-4 -translate-y-1/2 text-muted" />
                <input
                    ref={field}
                    id="search-input"
                    type="search"
                    autocomplete="off"
                    class="focusable w-full rounded-full bg-raised py-3.5 pr-4 pl-14 text-lg outline-none placeholder:text-muted"
                    placeholder={t('app.search.placeholder')}
                    value={input()}
                    onInput={(e) => onInput(e.currentTarget.value)}
                />
            </div>
            <Show when={term()} fallback={<Suggestions />}>
                <div class="mb-6 flex flex-wrap">
                    <For each={['', ...ROWS.map((r) => r[0])]}>
                        {(label) => (
                            <button type="button" data-nav aria-pressed={kind() === label} class={`bare focusable mr-2 mb-2 rounded-full px-4 py-1.5 text-sm ${kind() === label ? 'bg-soft text-black' : 'bg-raised text-soft'}`} onClick={() => setKind(label)}>
                                {label ? t(label) : t('common.all')}
                            </button>
                        )}
                    </For>
                </div>
                <Results term={term} kind={kind} />
                <Slot name="search.results" ctx={{ term: term(), kind: kind() }} />
            </Show>
        </AppShell>
    );
}
