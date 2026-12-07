import { createResource, For } from 'solid-js';
import { router } from '../../../lib/inertia';
import { formatRuntime, listItems } from '../../../lib/items';
import { Shows_episodes } from '../../../api/apis/Shows';
import type { Item } from '../../../api/types.gen';
import { nativePlay } from '../../../platform/playLink';
import ListRow from '../../molecules/ListRow';
import { start } from '../Library/selectionStore';

/** The episodes of a season, as list rows: thumbnail, « 1. Nom », runtime, rating, synopsis, Played, Favorite, menu and progress. */
export default function Episodes(props: { item: Item }) {
    const [episodes] = createResource(() =>
        listItems(Shows_episodes({ path: { seriesId: props.item.SeriesId ?? '' }, query: { seasonId: props.item.Id, fields: 'Overview' } })),
    );

    return (
        <section class="mb-10">
            <ol class="divide-y divide-line">
                <For each={episodes()}>
                    {(e) => (
                        <li>
                            <ListRow
                                item={e}
                                image="large"
                                imageKind="Thumb"
                                lines={[`${e.IndexNumber}. ${e.Name}`]}
                                overview
                                side={[formatRuntime(e.RunTimeTicks), ...(e.CommunityRating ? [`★ ${e.CommunityRating.toFixed(1)}`] : [])]}
                                progress
                                onPlay={() => nativePlay([e.Id], e.UserData?.PlaybackPositionTicks) || router.visit(`/web/items/${e.Id}/play`)}
                                menu={{ inList: true, siblings: episodes(), onSelect: () => start(e) }}
                            />
                        </li>
                    )}
                </For>
            </ol>
        </section>
    );
}
