import { For, Show, createResource, type Resource } from 'solid-js';
import { Dashboard_storageInfo } from '../../../../api/apis/Dashboard';
import type { FolderStorage, Info, Storage } from '../../../../api/types.gen';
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

const labels = (): [Exclude<keyof Storage, 'Libraries'>, string][] => [
    ['ProgramDataFolder', t('adminui.storage.programData')],
    ['WebFolder', t('adminui.storage.web')],
    ['ImageCacheFolder', t('adminui.storage.imageCache')],
    ['CacheFolder', t('adminui.storage.cache')],
    ['LogFolder', t('adminui.storage.logs')],
    ['InternalMetadataFolder', t('adminui.storage.metadata')],
    ['TranscodingTempFolder', t('adminui.storage.transcoding')],
];
const gb = (n: number) => t('adminui.storage.gb', { size: (n / 1e9).toFixed(1) });

function Bar(props: { folder: FolderStorage }) {
    const total = () => props.folder.FreeSpace + props.folder.UsedSpace;
    const known = () => props.folder.FreeSpace >= 0 && props.folder.UsedSpace >= 0 && total() > 0;
    return (
        <div class="grid gap-1">
            <div class="h-1.5 rounded bg-white/10">
                <div class="h-1.5 rounded bg-accent" style={{ width: `${known() ? (props.folder.UsedSpace / total()) * 100 : 0}%` }} />
            </div>
            <p class="text-xs text-muted">{known() ? t('adminui.storage.usage', { used: gb(props.folder.UsedSpace), free: gb(props.folder.FreeSpace) }) : t('adminui.storage.unknown')}</p>
        </div>
    );
}

/** Server and library folders with their disk usage (`/System/Info/Storage`); falls back to `/System/Info` paths. */
export default function Paths(props: { info: Resource<Info> }) {
    const [storage] = createResource(() => Dashboard_storageInfo());
    const folders = () => labels().map(([key, label]) => [label, storage()?.[key]] as const).filter(([, f]) => f);
    return (
        <section class="dashboard-card md:col-span-2">
            <h2 class="section-title">{t('adminui.storage.pathsTitle')}</h2>
            <Alert text={props.info.error && message(props.info.error)} />
            <Alert text={storage.error && message(storage.error)} />
            <Show
                when={!storage.error}
                fallback={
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
                }
            >
                <ul class="grid gap-4 text-sm md:grid-cols-2">
                    <For each={folders()}>
                        {([label, f]) => (
                            <li class="grid content-start gap-1">
                                <p>{label}</p>
                                <p class="break-all text-muted">{f!.Path}</p>
                                <Bar folder={f!} />
                            </li>
                        )}
                    </For>
                    <For each={storage()?.Libraries ?? []}>
                        {(lib) => (
                            <For each={lib.Folders}>
                                {(f) => (
                                    <li class="grid content-start gap-1">
                                        <p>{lib.Name}</p>
                                        <p class="break-all text-muted">{f.Path}</p>
                                        <Bar folder={f} />
                                    </li>
                                )}
                            </For>
                        )}
                    </For>
                </ul>
            </Show>
        </section>
    );
}
