import { createResource, For, Match, Show, Switch, lazy } from 'solid-js';
import { api, FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import { listItems } from '../../../lib/items';
import Row from '../../molecules/Row';
import { loadDisplay, loadUser } from '../Preferences/common';
import type { BaseItem, CardShape } from '../../../types';
import { Shelf } from './Shelf';

const LiveTvSection = lazy(() => import('../LiveTv/HomeSection'));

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
        listItems(`/Users/${userId()}/Items/Resume`, { Limit: 12, Recursive: true, Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false, MediaTypes: props.media }),
    );
    return <Shelf title={props.title} shape={props.shape} res={res} />;
}

/** The home sections, in the order and presence chosen in the user's home preferences. */
export default function Feed() {
    const [views] = createResource(() => listItems('/UserViews', { userId: userId() }));
    const [settings] = createResource(() => Promise.all([loadUser(), loadDisplay()]).catch(() => undefined));
    const [next] = createResource(() =>
        listItems('/Shows/NextUp', { userId: userId(), Limit: 24, Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false }),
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
