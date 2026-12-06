import { createResource, For, lazy, Show, type JSX } from 'solid-js';
import { api, FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { listItems } from '../../../lib/items';
import Row from '../../molecules/Row';
import { loadDisplay, loadUser } from '../Preferences/common';
import type { BaseItem } from '../../../types';
import { Shelf } from './Shelf';

const LiveTvSection = lazy(() => import('../LiveTv/HomeSection'));

const DEFAULT_SECTIONS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'resumebook', 'livetv', 'nextup', 'latestmedia'];

const resume = (media: string) => () =>
    listItems(`/Users/${userId()}/Items/Resume`, { Limit: 12, Recursive: true, Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false, MediaTypes: media });

/** The home sections, in the order and presence chosen in the user's home preferences. */
export default function Feed() {
    const [views] = createResource(() => listItems('/UserViews', { userId: userId() }));
    const [settings] = createResource(() => Promise.all([loadUser(), loadDisplay()]).catch(() => undefined));
    const config = () => settings()?.[0].Configuration;
    const sections = () => DEFAULT_SECTIONS.map((fallback, i) => settings()?.[1].CustomPrefs[`homesection${i}`] || fallback);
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
                load={() => listItems('/Shows/NextUp', { userId: userId(), Limit: 24, Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false })}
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
                            api<BaseItem[]>(`/Users/${userId()}/Items/Latest`, {
                                query: { ParentId: view.Id, Limit: 16, Fields: FIELDS, ...IMAGE_QUERY, GroupItems: true, IsPlayed: config()?.HidePlayedInLatest ? false : undefined },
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
