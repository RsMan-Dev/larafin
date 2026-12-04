import { createResource, For, Show, onCleanup, onMount } from 'solid-js';
import type { Resource } from 'solid-js';
import { api, FIELDS, IMAGE_QUERY, userId } from '../api';
import AppShell from '../components/AppShell';
import { SIZE } from '../components/Card';
import Row from '../components/Row';
import { installNav } from '../nav';
import type { BaseItem, CardShape, ItemsResult } from '../types';

const SKELETON = Array.from({ length: 6 }, (_, i) => ({ Id: `${i}`, Name: '', Type: '' }) as BaseItem);

const placeholder = (shape: CardShape) => () => {
    const [w, h] = SIZE[shape];
    return (
        <div class="shrink-0 rounded-lg bg-raised" style={{ width: `var(--card-${shape})`, 'aspect-ratio': `${w} / ${h}` }} />
    );
};

const list = (path: string, query: Record<string, string | number | boolean>) =>
    api<ItemsResult>(path, { query }).then((r) => r.Items, () => []);

/** A shelf fed by a resource: skeleton cards while loading, nothing when empty. */
function Shelf(props: { title: string; href?: string; shape: CardShape; res: Resource<BaseItem[]> }) {
    const items = () => (props.res.loading ? SKELETON : (props.res() ?? []));
    return (
        <Row
            title={props.title}
            href={props.href}
            shape={props.shape}
            items={items()}
            card={props.res.loading ? placeholder(props.shape) : undefined}
        />
    );
}

function Latest(props: { view: BaseItem }) {
    const [res] = createResource(() =>
        api<BaseItem[]>(`/Users/${userId()}/Items/Latest`, {
            query: { ParentId: props.view.Id, Limit: 16, Fields: FIELDS, ...IMAGE_QUERY, GroupItems: true },
        }).catch(() => []),
    );
    return (
        <Shelf
            title={`${props.view.Name}, ajouts récents`}
            href={`/web/libraries/${props.view.Id}`}
            shape={props.view.CollectionType === 'music' ? 'square' : 'portrait'}
            res={res}
        />
    );
}

function Feed() {
    const [views] = createResource(() => list('/UserViews', { userId: userId() }));
    const resume = (type: string) => () =>
        list(`/Users/${userId()}/Items/Resume`, {
            Limit: 12,
            Recursive: true,
            Fields: FIELDS,
            ...IMAGE_QUERY,
            EnableTotalRecordCount: false,
            MediaTypes: type,
        });
    const [videos] = createResource(resume('Video'));
    const [audio] = createResource(resume('Audio'));
    const [next] = createResource(() =>
        list('/Shows/NextUp', { userId: userId(), Limit: 24, Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false }),
    );
    const latest = () => (views() ?? []).filter((v) => !['boxsets', 'playlists', 'livetv'].includes(v.CollectionType ?? ''));

    return (
        <>
            <Shelf title="Mes médias" shape="backdrop" res={views} />
            <Shelf title="Reprendre" shape="backdrop" res={videos} />
            <Shelf title="Reprendre l'écoute" shape="square" res={audio} />
            <Shelf title="À suivre" shape="backdrop" res={next} />
            <For each={latest()}>{(view) => <Latest view={view} />}</For>
        </>
    );
}

const GROUPS = [
    ['Films', 'Movie', 'portrait'],
    ['Séries', 'Series', 'portrait'],
    ['Épisodes', 'Episode', 'backdrop'],
    ['Collections', 'BoxSet', 'portrait'],
    ['Artistes', 'MusicArtist', 'square'],
    ['Albums', 'MusicAlbum', 'square'],
] as const;

function Favorites() {
    const rows = GROUPS.map(([title, type, shape]) => ({
        title,
        shape,
        res: createResource(() =>
            list(`/Users/${userId()}/Items`, {
                Filters: 'IsFavorite',
                Recursive: true,
                IncludeItemTypes: type,
                SortBy: 'SortName',
                Fields: FIELDS,
                ...IMAGE_QUERY,
            }),
        )[0],
    }));
    const [persons] = createResource(() => list('/Persons', { userId: userId(), IsFavorite: true }));
    const empty = () => [...rows.map((r) => r.res), persons].every((r) => !r.loading && !r()?.length);

    return (
        <>
            <For each={rows}>{(r) => <Shelf title={r.title} shape={r.shape} res={r.res} />}</For>
            <Shelf title="Personnes" shape="portrait" res={persons} />
            <Show when={empty()}>
                <div class="mx-auto mt-24 max-w-md text-center text-lg text-muted">Aucun favori</div>
            </Show>
        </>
    );
}

export default function Home() {
    onMount(() => onCleanup(installNav()));
    const favorites = new URLSearchParams(location.search).get('tab') === 'favorites';

    return (
        <AppShell
            tabs={[
                { label: 'Accueil', href: '/web', icon: 'home', current: !favorites },
                { label: 'Favoris', href: '/web?tab=favorites', icon: 'favorite', current: favorites },
            ]}
        >
            <Show when={favorites} fallback={<Feed />}>
                <Favorites />
            </Show>
        </AppShell>
    );
}
