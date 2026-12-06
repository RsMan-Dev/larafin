import { createResource, For, Show } from 'solid-js';
import { Link } from '../../../lib/inertia';
import { api, userId } from '../../../lib/api';
import type { BaseItem, ItemsResult } from '../../../types';
import { player } from '../../../player/controller';
import Row from '../../molecules/Row';

type Chapter = { Name?: string; StartPositionTicks: number; ImageTag?: string };

const fetchItems = (path: string, query: Record<string, string | number | boolean> = {}) =>
    api<ItemsResult | BaseItem[]>(path, { query: { userId: userId(), ...query } }).then(
        (r) => (Array.isArray(r) ? r : r.Items),
        () => [] as BaseItem[],
    );

const clock = (ticks: number) => {
    const s = Math.floor(ticks / 10_000_000);
    const two = (n: number) => String(n).padStart(2, '0');
    return `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}`;
};

/** Chapter thumbnails; like the reference, the section stays hidden when chapters carry no image. */
export function Scenes(props: { item: BaseItem }) {
    const chapters = () => (props.item.Chapters ?? []) as Chapter[];

    return (
        <Show when={chapters()[0]?.ImageTag}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">Scènes</h2>
                <ul class="scroller flex space-x-3 overflow-x-auto py-1.5">
                    <For each={chapters()}>
                        {(c, i) => (
                            <li>
                                <button
                                    type="button"
                                    class="bare focusable w-[16rem] shrink-0 text-left max-md:w-[11rem]"
                                    data-nav
                                    onClick={() => void player.play([props.item.Id], c.StartPositionTicks)}
                                >
                                    <Show when={c.ImageTag}>
                                        {(tag) => (
                                            <img
                                                src={`/Items/${props.item.Id}/Images/Chapter/${i()}?maxWidth=480&tag=${tag()}`}
                                                alt=""
                                                loading="lazy"
                                                class="aspect-video w-full rounded-2xl border border-edge bg-raised object-cover"
                                                onError={(e) => e.currentTarget.removeAttribute('src')}
                                            />
                                        )}
                                    </Show>
                                    <span class="mt-2 block truncate">{c.Name}</span>
                                    <span class="block text-[0.86rem] text-muted">{clock(c.StartPositionTicks)}</span>
                                </button>
                            </li>
                        )}
                    </For>
                </ul>
            </section>
        </Show>
    );
}

/** Bonus content, then the other parts of a split video. */
export function Specials(props: { item: BaseItem }) {
    const [features] = createResource(() =>
        (props.item.SpecialFeatureCount as number) > 0 ? fetchItems(`/Users/${userId()}/Items/${props.item.Id}/SpecialFeatures`) : [],
    );
    const [parts] = createResource(() =>
        (props.item.PartCount as number) > 1 ? fetchItems(`/Videos/${props.item.Id}/AdditionalParts`) : [],
    );

    return (
        <>
            <Row title="Bonus" items={features() ?? []} shape="backdrop" />
            <Row title="Parties supplémentaires" items={parts() ?? []} shape="backdrop" />
        </>
    );
}

/** Upcoming broadcasts of a series, for a live TV library. */
export function Schedule(props: { item: BaseItem }) {
    const [programs] = createResource(() =>
        fetchItems('/LiveTv/Programs', { LibrarySeriesId: props.item.Id, HasAired: false, SortBy: 'StartDate', Limit: 50, EnableUserData: false }),
    );
    const when = (d?: unknown) => (typeof d === 'string' ? new Date(d).toLocaleString('fr-FR', { weekday: 'long', day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' }) : '');

    return (
        <Show when={programs()?.length}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">Planning</h2>
                <ol class="divide-y divide-line">
                    <For each={programs()}>
                        {(p) => (
                            <li>
                                <Link href={`/web/items/${p.Id}`} class="focusable flex justify-between space-x-4 px-3 py-2" data-nav>
                                    <span class="truncate">{(p.EpisodeTitle as string | undefined) ?? p.Name}</span>
                                    <span class="shrink-0 text-muted">
                                        {p.ChannelName as string} · {when(p.StartDate)}
                                    </span>
                                </Link>
                            </li>
                        )}
                    </For>
                </ol>
            </section>
        </Show>
    );
}
