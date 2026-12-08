import { createResource, For, Show } from 'solid-js';
import { Link } from '../../../lib/inertia';
import { userId } from '../../../lib/api';
import { Extras_specialFeaturesForUser } from '../../../api/apis/Extras';
import { Versions_parts } from '../../../api/apis/Versions';
import { LiveTv_programs } from '../../../api/apis/LiveTv';
import type { Item } from '../../../api/types.gen';
import Row from '../../molecules/Row';
import { t, date } from '../../../lib/i18n';

/** Bonus content, then the other parts of a split video. */
export function Specials(props: { item: Item }) {
    const [features] = createResource(() =>
        (props.item.SpecialFeatureCount ?? 0) > 0 ? Extras_specialFeaturesForUser({ path: { userId: userId(), itemId: props.item.Id } }).catch(() => []) : [],
    );
    const [parts] = createResource(() =>
        (props.item.PartCount ?? 0) > 1 ? Versions_parts({ path: { itemId: props.item.Id } }).then((r) => r.Items, () => []) : [],
    );

    return (
        <>
            <Row title={t('item.details.extras.bonus')} items={features() ?? []} shape="backdrop" />
            <Show when={parts()?.length}>
                <section class="mb-10">
                    <h2 class="mb-3 text-[1.4rem] font-semibold">{t('item.details.extras.parts')}</h2>
                    <ul>
                        <For each={parts()}>{(p) => <li class="text-soft">{p.Name ?? p.Path}</li>}</For>
                    </ul>
                </section>
            </Show>
        </>
    );
}

/** Upcoming broadcasts of a series, for a live TV library. */
export function Schedule(props: { item: Item }) {
    const [programs] = createResource(() =>
        LiveTv_programs({ query: { librarySeriesId: props.item.Id, hasAired: false, sortBy: 'StartDate', limit: 50 } }).then((r) => r.Items, () => []),
    );
    const when = (d?: string | null) => (d ? date(d, { weekday: 'long', day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' }) : '');

    return (
        <Show when={programs()?.length}>
            <section class="mb-10">
                <h2 class="mb-3 text-[1.4rem] font-semibold">{t('item.details.extras.schedule')}</h2>
                <ol class="divide-y divide-line">
                    <For each={programs()}>
                        {(p) => (
                            <li>
                                <Link href={`/web/items/${p.Id}`} class="focusable flex justify-between space-x-4 px-3 py-2" data-nav>
                                    <span class="truncate">{p.EpisodeTitle ?? p.Name}</span>
                                    <span class="shrink-0 text-muted">
                                        {p.ChannelName ?? ''} · {when(p.StartDate)}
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
