import { createMemo, createResource, For, lazy, type ComponentProps, type JSX } from 'solid-js';
import { Items_userViewsUsersByUserIdViews } from '../../../api/apis/Items';
import { Latest_latestUsersByUserId, Latest_resumeUsersByUserIdItems } from '../../../api/apis/Latest';
import { Shows_nextUp } from '../../../api/apis/Shows';
import { FIELDS, IMAGE_QUERY, userId } from '../../../lib/api';
import Row from '../../molecules/Row';
import { loadDisplay, loadUser, type UserDto } from '../Preferences/common';
import type { DisplayPrefs } from '../../../api/types.gen';
import { Shelf } from './Shelf';
import { applyFilter } from '../../../extensions/slots';
import { t } from '../../../lib/i18n';

const LiveTvSection = lazy(() => import('../LiveTv/HomeSection'));

const DEFAULT_SECTIONS = ['smallLibraryTiles', 'resume', 'resumeaudio', 'resumebook', 'livetv', 'nextup', 'latestmedia'];

const LIST = { fields: FIELDS, ...IMAGE_QUERY, enableTotalRecordCount: false };
const resume = (mediaTypes: string) => () => Latest_resumeUsersByUserIdItems({ path: { userId: userId() }, query: { ...LIST, limit: 12, recursive: true, mediaTypes } });

/** The plain home shelves, keyed by their home section setting. */
const SHELVES: Record<string, ComponentProps<typeof Shelf>> = {
    resume: { title: 'app.home.resume', shape: 'backdrop', load: resume('Video') }, // i18n-ignore
    resumeaudio: { title: 'app.home.resumeAudio', shape: 'square', load: resume('Audio') }, // i18n-ignore
    resumebook: { title: 'app.home.resumeBook', shape: 'portrait', load: resume('Book') }, // i18n-ignore
    nextup: { title: 'app.home.nextUp', shape: 'backdrop', load: () => Shows_nextUp({ query: { ...LIST, limit: 24 } }) }, // i18n-ignore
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
        smallLibraryTiles: () => <Row title={t('app.home.myMedia')} shape="backdrop" items={mine()} />,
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
                                  title={t('app.home.latest', { name: String(view.Name) })}
                                  href={`/web/libraries/${view.Id}`}
                                  shape={view.CollectionType === 'music' ? 'square' : 'portrait'}
                                  load={() =>
                                      Latest_latestUsersByUserId({
                                          path: { userId: userId() },
                                          query: { parentId: view.Id, limit: 16, fields: FIELDS, ...IMAGE_QUERY, isPlayed: config()?.HidePlayedInLatest ? false : undefined },
                                      })
                                  }
                              />
                          ),
                      }));
                  if (section in SHELVES) return [{ key: section, section, view: () => <Shelf {...SHELVES[section]} title={t(SHELVES[section].title)} /> }];
                  return home[section] ? [{ key: section, section, view: home[section] }] : [];
              }).map(once),
    );

    return <For each={applyFilter('home.sections', entries())}>{(entry) => entry.view()}</For>;
}
