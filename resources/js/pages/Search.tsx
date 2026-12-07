import { For, Show, createResource, createSignal, onCleanup, onMount } from 'solid-js';
import { debounce } from '@solid-primitives/scheduled';
import { Link, router } from '../lib/inertia';
import { FIELDS, IMAGE_QUERY, userId } from '../lib/api';
import { itemHref } from '../lib/items';
import { Browse_persons } from '../api/apis/Browse';
import { Items_indexUsersByUserId } from '../api/apis/Items';
import AppShell from '../components/templates/AppShell';
import Icon from '../components/atoms/Icon';
import Row from '../components/molecules/Row';
import { installNav } from '../input/nav';
import type { Entry } from '../lib/items';
import type { CardShape } from '../types';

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

const findPersons = (term: string) =>
    Browse_persons({ query: { searchTerm: term, limit: 24, fields: FIELDS, ...IMAGE_QUERY } }).then((r) => r.Items, () => []);

const ROWS: [string, CardShape, (term: string) => Promise<Entry[]>][] = [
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
        res: createResource(() => (props.kind() === '' || props.kind() === title ? props.term() || null : null), fetch)[0],
    }));
    const none = () => rows.every((r) => !r.res.loading && !r.res()?.length);

    return (
        <>
            <For each={rows}>
                {(r) => <Row title={r.title} shape={r.shape} items={r.res.loading ? [] : (r.res() ?? [])} />}
            </For>
            <Show when={none()}>
                <p class="empty">Aucun résultat</p>
            </Show>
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
    const search = debounce((value: string) => {
        const q = value.trim();
        setTerm(q);
        router.get('/web/search', { q }, { preserveState: true, replace: true });
    }, 300);

    const onInput = (value: string) => {
        setInput(value);
        search(value);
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
                            <button type="button" data-nav aria-pressed={kind() === label} class={`bare focusable mr-2 mb-2 rounded-full px-4 py-1.5 text-sm ${kind() === label ? 'bg-soft text-black' : 'bg-raised text-soft'}`} onClick={() => setKind(label)}>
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
