import { For, Show, createResource, createSignal, onCleanup, onMount } from 'solid-js';
import type { Resource } from 'solid-js';
import { Link, router } from 'inertia-adapter-solid';
import { api, FIELDS, IMAGE_QUERY, itemHref, userId } from '../api';
import AppShell from '../components/AppShell';
import Icon from '../components/Icon';
import Row from '../components/Row';
import { installNav } from '../nav';
import type { BaseItem, CardShape, ItemsResult } from '../types';

const list = (path: string, query: Record<string, string | number | boolean>) =>
    api<ItemsResult>(path, { query }).then((r) => r.Items, () => []);

const find = (types: string) => (term: string) =>
    list(`/Users/${userId()}/Items`, {
        searchTerm: term,
        IncludeItemTypes: types,
        Recursive: true,
        Limit: 24,
        Fields: FIELDS,
        ...IMAGE_QUERY,
    });

const findPersons = (term: string) =>
    list('/Persons', { searchTerm: term, userId: userId(), Limit: 24, Fields: FIELDS, ...IMAGE_QUERY });

const ROWS: [string, CardShape, (term: string) => Promise<BaseItem[]>][] = [
    ['Films', 'portrait', find('Movie')],
    ['Séries', 'portrait', find('Series')],
    ['Épisodes', 'backdrop', find('Episode')],
    ['Personnes', 'portrait', findPersons],
    ['Collections', 'portrait', find('BoxSet')],
    ['Artistes', 'square', find('MusicArtist')],
    ['Albums', 'square', find('MusicAlbum')],
    ['Morceaux', 'square', find('Audio')],
    ['Vidéos', 'backdrop', find('Video')],
];

/** One request per row for the debounced term; the resource drops stale answers. */
function Results(props: { term: () => string; kind: () => string }) {
    const rows = ROWS.map(([title, shape, fetch]) => ({
        title,
        shape,
        res: createResource(() => (props.kind() === '' || props.kind() === title ? props.term() || null : null), fetch)[0] as Resource<BaseItem[]>,
    }));
    const none = () => rows.every((r) => !r.res.loading && !r.res()?.length);

    return (
        <>
            <For each={rows}>
                {(r) => <Row title={r.title} shape={r.shape} items={r.res.loading ? [] : (r.res() ?? [])} />}
            </For>
            <Show when={none()}>
                <div class="mx-auto mt-24 max-w-md text-center text-lg text-muted">Aucun résultat</div>
            </Show>
        </>
    );
}

function Suggestions() {
    const [items] = createResource(() =>
        list(`/Users/${userId()}/Items`, {
            SortBy: 'IsFavoriteOrLiked,Random',
            IncludeItemTypes: 'Movie,Series',
            Recursive: true,
            Limit: 20,
        }),
    );

    return (
        <section>
            <h2 class="mb-4 text-[1.4rem] font-semibold">Suggestions</h2>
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
    onMount(() => onCleanup(installNav()));
    const [input, setInput] = createSignal(props.q ?? '');
    const [term, setTerm] = createSignal((props.q ?? '').trim());
    const [kind, setKind] = createSignal('');
    let timer = 0;
    onCleanup(() => clearTimeout(timer));

    const onInput = (value: string) => {
        setInput(value);
        clearTimeout(timer);
        timer = window.setTimeout(() => {
            const q = value.trim();
            setTerm(q);
            router.get('/web/search', { q }, { preserveState: true, replace: true });
        }, 300);
    };

    return (
        <AppShell title="Recherche" back>
            <div class="relative mb-8">
                <label for="search-input" class="sr-only">Rechercher</label>
                <Icon name="search" size={26} class="pointer-events-none absolute top-1/2 left-4 -translate-y-1/2 text-muted" />
                <input
                    id="search-input"
                    type="search"
                    autofocus
                    autocomplete="off"
                    class="focusable w-full rounded-full bg-raised py-3.5 pr-4 pl-14 text-lg outline-none placeholder:text-muted"
                    placeholder="Titres, personnes, albums…"
                    value={input()}
                    onInput={(e) => onInput(e.currentTarget.value)}
                />
            </div>
            <Show when={term()} fallback={<Suggestions />}>
                <div class="mb-6 flex flex-wrap">
                    <For each={['', ...ROWS.map((r) => r[0])]}>
                        {(label) => (
                            <button type="button" data-nav aria-pressed={kind() === label} class={`focusable mr-2 mb-2 rounded-full px-4 py-1.5 text-sm ${kind() === label ? 'bg-soft text-black' : 'bg-raised text-soft'}`} onClick={() => setKind(label)}>
                                {label || 'Tout'}
                            </button>
                        )}
                    </For>
                </div>
                <Results term={term} kind={kind} />
            </Show>
        </AppShell>
    );
}
