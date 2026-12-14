import { For, createResource } from 'solid-js';
import { Browse_counts } from '../../../../api/apis/Browse';
import type { Counts } from '../../../../api/types.gen';
import { message } from '../../../../lib/errors';
import { t } from '../../../../lib/i18n';
import Alert from '../../../atoms/Alert';

const LABELS: [keyof Counts, string][] = [
    ['MovieCount', 'admin.dashboard.movies'],
    ['SeriesCount', 'admin.dashboard.series'],
    ['EpisodeCount', 'admin.dashboard.episodes'],
    ['AlbumCount', 'admin.dashboard.albums'],
    ['SongCount', 'admin.dashboard.songs'],
    ['MusicVideoCount', 'admin.dashboard.musicVideos'],
    ['ArtistCount', 'admin.dashboard.artists'],
    ['BookCount', 'admin.dashboard.books'],
    ['ProgramCount', 'admin.dashboard.programs'],
    ['TrailerCount', 'admin.dashboard.trailers'],
    ['BoxSetCount', 'admin.dashboard.boxSets'],
];

/** Counts of each kind of item, the empty ones left out. */
export default function ItemCounts() {
    const [counts] = createResource(() => Browse_counts());
    return (
        <section class="dashboard-card">
            <h2 class="section-title">{t('admin.dashboard.itemCounts')}</h2>
            <Alert text={counts.error && message(counts.error)} />
            <dl class="grid gap-4 sm:grid-cols-3">
                <For each={LABELS.filter(([key]) => (counts()?.[key] ?? 0) > 0)}>
                    {([key, label]) => (
                        <div>
                            <dt class="text-sm text-muted">{t(label)}</dt>
                            <dd class="text-xl font-semibold">{counts()?.[key]}</dd>
                        </div>
                    )}
                </For>
            </dl>
        </section>
    );
}
