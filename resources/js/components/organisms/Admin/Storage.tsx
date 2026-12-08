import { For, createResource } from 'solid-js';
import { Dashboard_storageInfo } from '../../../api/apis/Dashboard';
import type { FolderStorage, Storage } from '../../../api/types.gen';
import { message } from '../../../lib/errors';
import { t } from '../../../lib/i18n';
import Alert from '../../atoms/Alert';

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

/** Folders of the server and of each library with their disk usage (`/System/Info/Storage`). */
export default function Storage() {
    const [info] = createResource(() => Dashboard_storageInfo());
    return (
        <section class="surface p-4 lg:col-span-2">
            <h2 class="section-title">{t('adminui.storage.title')}</h2>
            <Alert text={info.error && message(info.error)} />
            <ul class="grid gap-4 md:grid-cols-2">
                <For each={info.error ? [] : labels().map(([key, label]) => [label, info()?.[key]] as const).filter(([, f]) => f)}>
                    {([label, f]) => (
                        <li class="grid gap-1 text-sm">
                            <p>{label}</p>
                            <p class="truncate text-muted">{f!.Path}</p>
                            <Bar folder={f!} />
                        </li>
                    )}
                </For>
                <For each={info.error ? [] : (info()?.Libraries ?? [])}>
                    {(lib) => (
                        <For each={lib.Folders}>
                            {(f) => (
                                <li class="grid gap-1 text-sm">
                                    <p>{lib.Name}</p>
                                    <p class="truncate text-muted">{f.Path}</p>
                                    <Bar folder={f} />
                                </li>
                            )}
                        </For>
                    )}
                </For>
            </ul>
        </section>
    );
}
