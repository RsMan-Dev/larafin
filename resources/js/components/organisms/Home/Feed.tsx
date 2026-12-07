import { createMemo, createResource, For, lazy, type ComponentProps, type JSX } from 'solid-js';
import { Items_latestUsersByUserId, Items_resumeUsersByUserIdItems, Items_userViewsUsersByUserIdViews } from '../../../api/apis/Items';
import { Shows_nextUp } from '../../../api/apis/Shows';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import Row from '../../molecules/Row';
import { loadDisplay, loadUser, type UserDto } from '../Preferences/common';
import type { DisplayPrefs } from '../../../api/types.gen';
import { Shelf } from './Shelf';
import { applyFilter } from '../../../extensions/slots';

const LiveTvSection = lazy(() => import('../LiveTv/HomeSection'));

const DEFAULT_SECTIONS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'resumebook', 'livetv', 'nextup', 'latestmedia'];

const LIST = { fields: FIELDS, ...IMAGE_QUERY, enableTotalRecordCount: false };
const resume = (mediaTypes: string) => () => Items_resumeUsersByUserIdItems({ path: { userId: userId() }, query: { ...LIST, limit: 12, recursive: true, mediaTypes } });

/** The plain home shelves, keyed by their home section setting. */
const SHELVES: Record<string, ComponentProps<typeof Shelf>> = {
    resume: { title: 'Reprendre', shape: 'backdrop', load: resume('Video') },
    resumeaudio: { title: "Reprendre l'écoute", shape: 'square', load: resume('Audio') },
    resumebook: { title: 'Reprendre la lecture', shape: 'portrait', load: resume('Book') },
    nextup: { title: 'À suivre', shape: 'backdrop', load: () => Shows_nextUp({ query: { ...LIST, limit: 24 } }) },
};

/** A home shelf: `section` is its home section setting, `key` tells the libraries' latest apart. */
export type HomeEntry = { key: string; section: string; view: () => JSX.Element };

/** The home sections, in the order and presence chosen in the user's home preferences. */
export type FeedSent = { user?: UserDto; display?: DisplayPrefs; views?: Awaited<ReturnType<typeof Items_userViewsUsersByUserIdViews>> };

export default function Feed(props: { sent?: FeedSent }) {
    const [views] = createResource(() =>
        (props.sent?.views ? Promise.resolve(props.sent.views) : Items_userViewsUsersByUserIdViews({ path: { userId: userId() } })).then((r) => r.Items, () => []),
    );
    const [settings] = createResource(() => Promise.all([loadUser(props.sent?.user), loadDisplay(props.sent?.display)]).catch(() => undefined));
    const config = () => settings()?.[0].Configuration;
    const mine = () => (views() ?? []).filter((v) => !config()?.MyMediaExcludes?.includes(v.Id));

    const latest = () => mine().filter((v) => !['boxsets', 'playlists', 'livetv'].includes(v.CollectionType ?? '') && !(config()?.LatestItemsExcludes as string[] | undefined)?.includes(v.Id));
    const home: Record<string, () => JSX.Element> = {
        smallLibraryTiles: () => <Row title="Mes médias" shape="backdrop" items={mine()} />,
        livetv: () => views()?.some((v) => v.CollectionType === 'livetv') && <LiveTvSection />,
    };
    // An entry keeps its first object, so a shelf already drawn stays when the list changes.
    const kept = new Map<string, HomeEntry>();
    const once = (entry: HomeEntry) => kept.get(entry.key) ?? (kept.set(entry.key, entry), entry);
    // One entry per shelf, the libraries' latest each their own, so an extension may add, drop or reorder sections (`home.sections`).
    const entries = createMemo((): HomeEntry[] =>
        settings.state === 'pending'
            ? []
            : DEFAULT_SECTIONS.map((fallback, i) => settings()?.[1].CustomPrefs?.[`homesection${i}`] || fallback).flatMap((section): HomeEntry[] => {
                  if (section === 'latestmedia')
                      return latest().map((view) => ({
                          key: `latest:${view.Id}`,
                          section,
                          view: () => (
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
                          ),
                      }));
                  if (section in SHELVES) return [{ key: section, section, view: () => <Shelf {...SHELVES[section]} /> }];
                  return home[section] ? [{ key: section, section, view: home[section] }] : [];
              }).map(once),
    );

    return <For each={applyFilter('home.sections', entries())}>{(entry) => entry.view()}</For>;
}
