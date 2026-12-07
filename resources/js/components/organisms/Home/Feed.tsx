import { createResource, For, lazy, Show, type JSX } from 'solid-js';
import { Items_latestUsersByUserId, Items_resumeUsersByUserIdItems, Items_userViewsUsersByUserIdViews } from '../../../api/apis/Items';
import { Shows_nextUp } from '../../../api/apis/Shows';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import Row from '../../molecules/Row';
import { loadDisplay, loadUser } from '../Preferences/common';
import { Shelf, shelfItems } from './Shelf';

const LiveTvSection = lazy(() => import('../LiveTv/HomeSection'));

const DEFAULT_SECTIONS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'resumebook', 'livetv', 'nextup', 'latestmedia'];

const resume = (media: string) => () =>
    shelfItems(Items_resumeUsersByUserIdItems({ path: { userId: userId() }, query: { limit: 12, recursive: true, fields: FIELDS, ...IMAGE_QUERY, enableTotalRecordCount: false, mediaTypes: media } }));

/** The home sections, in the order and presence chosen in the user's home preferences. */
export default function Feed() {
    const [views] = createResource(() => Items_userViewsUsersByUserIdViews({ path: { userId: userId() } }).then((r) => r.Items, () => []));
    const [settings] = createResource(() => Promise.all([loadUser(), loadDisplay()]).catch(() => undefined));
    const config = () => settings()?.[0].Configuration;
    const sections = () => DEFAULT_SECTIONS.map((fallback, i) => settings()?.[1].CustomPrefs?.[`homesection${i}`] || fallback);
    const mine = () => (views() ?? []).filter((v) => !config()?.MyMediaExcludes?.includes(v.Id));

    const home: Record<string, () => JSX.Element> = {
        smallLibraryTiles: () => <Row title="Mes médias" shape="backdrop" items={mine()} />,
        resume: () => <Shelf title="Reprendre" shape="backdrop" load={resume('Video')} />,
        resumeaudio: () => <Shelf title="Reprendre l'écoute" shape="square" load={resume('Audio')} />,
        resumebook: () => <Shelf title="Reprendre la lecture" shape="portrait" load={resume('Book')} />,
        livetv: () => (
            <Show when={views()?.some((v) => v.CollectionType === 'livetv')}>
                <LiveTvSection />
            </Show>
        ),
        nextup: () => (
            <Shelf
                title="À suivre"
                shape="backdrop"
                load={() => shelfItems(Shows_nextUp({ query: { limit: 24, fields: FIELDS, ...IMAGE_QUERY, enableTotalRecordCount: false } }))}
            />
        ),
        latestmedia: () => (
            <For each={mine().filter((v) => !['boxsets', 'playlists', 'livetv'].includes(v.CollectionType ?? '') && !(config()?.LatestItemsExcludes as string[] | undefined)?.includes(v.Id))}>
                {(view) => (
                    <Shelf
                        title={`${view.Name}, ajouts récents`}
                        href={`/web/libraries/${view.Id}`}
                        shape={view.CollectionType === 'music' ? 'square' : 'portrait'}
                        load={() =>
                            Items_latestUsersByUserId({
                                path: { userId: userId() },
                                query: { parentId: view.Id, limit: 16, fields: FIELDS, ...IMAGE_QUERY, isPlayed: config()?.HidePlayedInLatest ? false : undefined },
                            })
                        }
                    />
                )}
            </For>
        ),
    };

    return (
        <Show when={settings.state !== 'pending'}>
            <For each={sections()}>{(section) => home[section]?.()}</For>
        </Show>
    );
}
