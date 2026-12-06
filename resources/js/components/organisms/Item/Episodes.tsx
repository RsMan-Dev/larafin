import { createResource, For } from 'solid-js';
import { router } from '../../../lib/inertia';
import { api, userId } from '../../../lib/api';
import { formatRuntime } from '../../../lib/items';
import type { BaseItem, ItemsResult } from '../../../types';
import ListRow from '../../molecules/ListRow';
import { start } from '../Library/selectionStore';

/** The episodes of a season, as list rows: thumbnail, « 1. Nom », runtime, rating, synopsis, Played, Favorite, menu and progress. */
export default function Episodes(props: { item: BaseItem }) {
    const [episodes] = createResource(() =>
        api<ItemsResult>(`/Shows/${props.item.SeriesId}/Episodes`, {
            query: { SeasonId: props.item.Id, userId: userId(), Fields: 'Overview' },
        }).then((r) => r.Items, () => []),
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
                                onPlay={() => router.visit(`/web/items/${e.Id}/play`)}
                                menu={{ inList: true, siblings: episodes(), onSelect: () => start(e) }}
                            />
                        </li>
                    )}
                </For>
            </ol>
        </section>
    );
}
