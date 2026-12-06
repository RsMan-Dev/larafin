import { createResource, Match, onCleanup, onMount, Show, Switch } from 'solid-js';
import { usePage } from '../lib/inertia';
import { api, userId } from '../lib/api';
import AppShell from '../components/templates/AppShell';
import Browse from '../components/organisms/Library/Browse';
import { Artists, Genres, MusicSuggestions, Playlists, Studios, Suggestions, Upcoming } from '../components/organisms/Library/Sections';
import { AUDIO_SORTS, DEFAULT_TABS, EPISODE_SORTS, ITEM_TYPE, TABS, error, fail } from '../components/organisms/Library/state';
import { loadDisplay } from '../components/organisms/Preferences/common';
import { installNav } from '../input/nav';
import type { BaseItem, SharedProps } from '../types';

export default function Library(props: { id: string }) {
    onMount(() => onCleanup(installNav()));
    const page = usePage<SharedProps>();
    const params = () => new URLSearchParams(page.url.split('?')[1] ?? '');

    const [view] = createResource(() =>
        api<BaseItem>(`/Users/${userId()}/Items/${props.id}`).catch((e) => (fail(e), undefined)),
    );
    const tabs = () => TABS[view()?.CollectionType ?? ''] ?? DEFAULT_TABS;
    const [prefs] = createResource(() => loadDisplay().catch(() => undefined));
    const landing = () => prefs()?.CustomPrefs[`landing-${props.id}`];
    const tab = () => params().get('tab') ?? (landing() && tabs().some((t) => t[0] === landing()) ? landing()! : tabs()[0][0]);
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
                    <Switch fallback={<Browse view={v()} params={params} types={type()} recursive={v().CollectionType !== 'homevideos'} sorts={v().CollectionType === 'music' ? AUDIO_SORTS : undefined} />}>
                        <Match when={tab() === 'suggestions'}>
                            <Show when={v().CollectionType === 'music'} fallback={<Suggestions view={v()} />}>
                                <MusicSuggestions view={v()} />
                            </Show>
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
                        <Match when={tab() === 'albumartists'}>
                            <Artists view={v()} album />
                        </Match>
                        <Match when={tab() === 'playlists'}>
                            <Playlists />
                        </Match>
                        <Match when={tab() === 'episodes'}>
                            <Browse view={v()} params={params} types="Episode" defaultView="thumb" sorts={EPISODE_SORTS} />
                        </Match>
                        <Match when={tab() === 'songs'}>
                            <Browse view={v()} params={params} types="Audio" defaultView="list" sorts={AUDIO_SORTS} />
                        </Match>
                    </Switch>
                )}
            </Show>
        </AppShell>
    );
}
