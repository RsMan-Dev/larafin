import { createResource, For, Show } from 'solid-js';
import { Link } from 'inertia-adapter-solid';
import { api, formatRuntime, imageUrl, userId } from '../../api';
import type { BaseItem, ItemsResult } from '../../types';
import Icon from '../Icon';

/** The episodes of a season: thumbnail, « 1. Nom », runtime, synopsis, played state and progress. */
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
                            <Link href={`/web/items/${e.Id}`} class="focusable flex space-x-4 rounded-lg p-3 hover:bg-white/5" data-nav>
                                <Show when={imageUrl(e, 'Thumb', 400)} fallback={<div class="h-[5.625rem] w-40 shrink-0 rounded bg-raised" />}>
                                    {(src) => <img src={src()} alt="" loading="lazy" class="h-[5.625rem] w-40 shrink-0 rounded bg-raised object-cover" />}
                                </Show>
                                <div class="min-w-0 flex-1">
                                    <p class="font-semibold">
                                        {e.IndexNumber}. {e.Name}
                                        <Show when={e.UserData?.Played}>
                                            <Icon name="check_circle" size={18} class="ml-2 align-middle text-accent" />
                                        </Show>
                                    </p>
                                    <p class="text-sm text-muted">
                                        {formatRuntime(e.RunTimeTicks)}
                                        <Show when={e.CommunityRating}>{(r) => <span> ★ {r().toFixed(1)}</span>}</Show>
                                    </p>
                                    <p class="line-clamp-3 text-sm text-soft">{e.Overview}</p>
                                    <Show when={e.UserData?.PlayedPercentage}>
                                        {(p) => <div class="mt-2 h-1 rounded bg-accent" style={{ width: `${p()}%` }} />}
                                    </Show>
                                </div>
                            </Link>
                        </li>
                    )}
                </For>
            </ol>
        </section>
    );
}
