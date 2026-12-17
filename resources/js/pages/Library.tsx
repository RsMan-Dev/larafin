import { createMemo, createResource, Show, type Accessor, type JSX } from 'solid-js';
import { useSearchParams } from '../lib/inertia';
import { userId } from '../lib/api';
import { Items_showForUser } from '../api/apis/Items';
import AppShell from '../components/templates/AppShell';
import Browse from '../components/organisms/Library/Browse';
import { Artists, Genres, MusicSuggestions, Playlists, Studios, Suggestions, Upcoming } from '../components/organisms/Library/Sections';
import { AUDIO_SORTS, DEFAULT_TABS, EPISODE_SORTS, ITEM_TYPE, TABS, error, fail } from '../components/organisms/Library/state';
import { loadDisplay } from '../components/organisms/Preferences/common';
import { t } from '../lib/i18n';
import Slot from '../extensions/Slot';
import { applyFilter } from '../extensions/slots';
import type { Detail, DisplayPrefs, View } from '../api/types.gen';

type Tab = { key: string; label: string; ext?: boolean };

// The folder kinds a library page can show; the other details are items, people, names.
const isView = (d: Detail): d is View => ['CollectionFolder', 'UserView', 'Folder', 'ManualPlaylistsFolder', 'UserRootFolder'].includes(d.Type);

export default function Library(props: { id: string; sent?: { view?: Detail; display?: DisplayPrefs } }) {
    const params = useSearchParams();

    const [view] = createResource(() =>
        (props.sent?.view ? Promise.resolve(props.sent.view) : Items_showForUser({ path: { userId: userId(), itemId: props.id } })).then((d) => (isView(d) ? d : undefined)).catch((e) => (fail(e), undefined)),
    );
    // ext: the tab is an extension's, drawn into the library.pane slot; its label is already translated.
    const tabs = createMemo(() =>
        applyFilter<Tab[]>('library.tabs', (TABS[view()?.CollectionType ?? ''] ?? DEFAULT_TABS).map(([key, label]) => ({ key, label })), { view: view() }),
    );
    const [prefs] = createResource(() => loadDisplay(props.sent?.display).catch(() => undefined));
    const landing = () => prefs()?.CustomPrefs?.[`landing-${props.id}`];
    // A memo: a sort or filter change in the URL must not rebuild the tab.
    const tab = createMemo(() => params().get('tab') ?? (landing() && tabs().some((x) => x.key === landing()) ? landing()! : tabs()[0].key));
    const type = () => ITEM_TYPE[view()?.CollectionType ?? ''];

    const panes: Record<string, (v: Accessor<View>) => JSX.Element> = {
        suggestions: (v) => (
            <Show when={v().CollectionType === 'music'} fallback={<Suggestions view={v()} />}>
                <MusicSuggestions view={v()} />
            </Show>
        ),
        upcoming: (v) => <Upcoming view={v()} />,
        favorites: (v) => <Browse view={v()} params={params} types={type()} favorite />,
        collections: (v) => <Browse view={v()} params={params} types="BoxSet" />,
        genres: (v) => <Genres view={v()} types={type()} />,
        studios: (v) => <Studios view={v()} />,
        artists: (v) => <Artists view={v()} />,
        albumartists: (v) => <Artists view={v()} album />,
        playlists: () => <Playlists />,
        episodes: (v) => <Browse view={v()} params={params} types="Episode" defaultView="thumb" sorts={EPISODE_SORTS} />,
        songs: (v) => <Browse view={v()} params={params} types="Audio" defaultView="list" sorts={AUDIO_SORTS} />,
    };
    const browse = (v: Accessor<View>) => <Browse view={v()} params={params} types={type()} recursive={v().CollectionType !== 'homevideos'} sorts={v().CollectionType === 'music' ? AUDIO_SORTS : undefined} />;
    return (
        <AppShell
            title={view()?.Name}
            back
            tabs={view() ? tabs().map((x) => ({ label: x.ext ? x.label : t(x.label), href: `/web/libraries/${props.id}?tab=${x.key}`, current: x.key === tab() })) : undefined}
        >
            <Show when={error()}>
                <p class="mb-4 rounded-lg bg-red-500/20 px-4 py-2 text-sm text-red-200">{error()}</p>
            </Show>
            <Show when={view()}>
                {/* The fragment tracks tab(): Show runs its callback untracked. */}
                {(v) => <>{tabs().find((x) => x.key === tab())?.ext ? <Slot name="library.pane" ctx={{ view: v(), tab: tab() }} /> : (panes[tab()] ?? browse)(v)}</>}
            </Show>
        </AppShell>
    );
}
