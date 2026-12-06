import { createResource, For, Match, Show, Switch, lazy, onCleanup, onMount } from 'solid-js';
import type { Resource } from 'solid-js';
import { api, FIELDS, IMAGE_QUERY, userId } from '../lib/api';
import AppShell from '../components/templates/AppShell';
import { SIZE } from '../components/molecules/Card';
import { loadDisplay, loadUser } from '../components/organisms/Preferences/common';
const LiveTvSection = lazy(() => import('../components/organisms/LiveTv/HomeSection'));
import Row from '../components/molecules/Row';
import { installNav } from '../input/nav';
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

function Latest(props: { view: BaseItem; hidePlayed?: boolean }) {
    const [res] = createResource(() =>
        api<BaseItem[]>(`/Users/${userId()}/Items/Latest`, {
            query: { ParentId: props.view.Id, Limit: 16, Fields: FIELDS, ...IMAGE_QUERY, GroupItems: true, IsPlayed: props.hidePlayed ? false : undefined },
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

const DEFAULT_SECTIONS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'resumebook', 'livetv', 'nextup', 'latestmedia'];

function Resume(props: { title: string; media: string; shape: CardShape }) {
    const [res] = createResource(() =>
        list(`/Users/${userId()}/Items/Resume`, { Limit: 12, Recursive: true, Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false, MediaTypes: props.media }),
    );
    return <Shelf title={props.title} shape={props.shape} res={res} />;
}

/** The home sections, in the order and presence chosen in the user's home preferences. */
function Feed() {
    const [views] = createResource(() => list('/UserViews', { userId: userId() }));
    const [settings] = createResource(() => Promise.all([loadUser(), loadDisplay()]).catch(() => undefined));
    const [next] = createResource(() =>
        list('/Shows/NextUp', { userId: userId(), Limit: 24, Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false }),
    );
    const config = () => settings()?.[0].Configuration;
    const sections = () => DEFAULT_SECTIONS.map((fallback, i) => settings()?.[1].CustomPrefs[`homesection${i}`] || fallback);
    const mine = () => (views() ?? []).filter((v) => !config()?.MyMediaExcludes?.includes(v.Id));
    const latest = () =>
        mine().filter((v) => !['boxsets', 'playlists', 'livetv'].includes(v.CollectionType ?? '') && !(config()?.LatestItemsExcludes as string[] | undefined)?.includes(v.Id));

    return (
        <Show when={settings.state !== 'pending'}>
            <For each={sections()}>
                {(section) => (
                    <Switch>
                        <Match when={section === 'smallLibraryTiles'}>
                            <Row title="Mes médias" shape="backdrop" items={mine()} />
                        </Match>
                        <Match when={section === 'resume'}>
                            <Resume title="Reprendre" media="Video" shape="backdrop" />
                        </Match>
                        <Match when={section === 'resumeaudio'}>
                            <Resume title="Reprendre l'écoute" media="Audio" shape="square" />
                        </Match>
                        <Match when={section === 'resumebook'}>
                            <Resume title="Reprendre la lecture" media="Book" shape="portrait" />
                        </Match>
                        <Match when={section === 'livetv' && (views() ?? []).some((v) => v.CollectionType === 'livetv')}>
                            <LiveTvSection />
                        </Match>
                        <Match when={section === 'nextup'}>
                            <Shelf title="À suivre" shape="backdrop" res={next} />
                        </Match>
                        <Match when={section === 'latestmedia'}>
                            <For each={latest()}>{(view) => <Latest view={view} hidePlayed={config()?.HidePlayedInLatest} />}</For>
                        </Match>
                    </Switch>
                )}
            </For>
        </Show>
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
                <p class="empty">Aucun favori</p>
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
