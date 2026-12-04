import { createResource, Match, onCleanup, onMount, Show, Switch } from 'solid-js';
import { usePage } from 'inertia-adapter-solid';
import { api, setApi, userId } from '../api';
import AppShell from '../components/AppShell';
import Browse from '../components/Library/Browse';
import { Artists, Genres, Studios, Suggestions, Upcoming } from '../components/Library/Sections';
import { DEFAULT_TABS, ITEM_TYPE, TABS, error, fail } from '../components/Library/state';
import { installNav } from '../nav';
import type { BaseItem, SharedProps } from '../types';

export default function Library(props: { id: string }) {
    onMount(() => onCleanup(installNav()));
    const page = usePage<SharedProps>();
    setApi(page.props.api);
    const params = () => new URLSearchParams(page.url.split('?')[1] ?? '');

    const [view] = createResource(() =>
        api<BaseItem>(`/Users/${userId()}/Items/${props.id}`).catch((e) => (fail(e), undefined)),
    );
    const tabs = () => TABS[view()?.CollectionType ?? ''] ?? DEFAULT_TABS;
    const tab = () => params().get('tab') ?? tabs()[0][0];
    const type = () => ITEM_TYPE[view()?.CollectionType ?? ''];

    return (
        <AppShell
            title={view()?.Name}
            back
            tabs={view() ? tabs().map(([key, label]) => ({ label, href: `/web/libraries/${props.id}?tab=${key}`, current: key === tab() })) : undefined}
        >
            <Show when={error()}>
                <p class="mb-4 rounded-lg bg-red-500/20 px-4 py-2 text-sm text-red-200">{error()}</p>
            </Show>
            <Show when={view()}>
                {(v) => (
                    <Switch fallback={<Browse view={v()} params={params} types={type()} />}>
                        <Match when={tab() === 'suggestions'}>
                            <Suggestions view={v()} />
                        </Match>
                        <Match when={tab() === 'upcoming'}>
                            <Upcoming view={v()} />
                        </Match>
                        <Match when={tab() === 'favorites'}>
                            <Browse view={v()} params={params} types={type()} favorite />
                        </Match>
                        <Match when={tab() === 'collections'}>
                            <Browse view={v()} params={params} types="BoxSet" />
                        </Match>
                        <Match when={tab() === 'genres'}>
                            <Genres view={v()} types={type()} />
                        </Match>
                        <Match when={tab() === 'studios'}>
                            <Studios view={v()} />
                        </Match>
                        <Match when={tab() === 'artists'}>
                            <Artists view={v()} />
                        </Match>
                        <Match when={tab() === 'songs'}>
                            <Browse view={v()} params={params} types="Audio" defaultView="list" />
                        </Match>
                    </Switch>
                )}
            </Show>
        </AppShell>
    );
}
