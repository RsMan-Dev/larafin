import { For, type Resource } from 'solid-js';
import type { Info } from '../../../../api/types.gen';
import { message } from '../../../../lib/errors';
import { t } from '../../../../lib/i18n';
import Alert from '../../../atoms/Alert';

const PATHS: [keyof Info, string][] = [
    ['WebPath', 'admin.dashboard.webPath'],
    ['CachePath', 'admin.dashboard.cachePath'],
    ['LogPath', 'admin.dashboard.logPath'],
    ['InternalMetadataPath', 'admin.dashboard.internalMetadataPath'],
    ['TranscodingTempPath', 'admin.dashboard.transcodingPath'],
];

/** Server folders from `/System/Info`; an empty one is left out. */
export default function Paths(props: { info: Resource<Info> }) {
    return (
        <section class="dashboard-card">
            <h2 class="section-title">{t('admin.dashboard.paths')}</h2>
            <Alert text={props.info.error && message(props.info.error)} />
            <dl class="grid gap-3 text-sm">
                <For each={PATHS.filter(([key]) => props.info()?.[key])}>
                    {([key, label]) => (
                        <div>
                            <dt class="text-muted">{t(label)}</dt>
                            <dd class="break-all">{String(props.info()?.[key])}</dd>
                        </div>
                    )}
                </For>
            </dl>
        </section>
    );
}
