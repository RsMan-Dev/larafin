import { For, createResource } from 'solid-js';
import { api } from '../../../lib/api';
import { message } from '../../../lib/errors';
import Alert from '../../atoms/Alert';

type Folder = { Path: string; FreeSpace: number; UsedSpace: number; StorageType?: string };
type Info = Record<string, Folder | { Id: string; Name: string; Folders: Folder[] }[]>;

const LABELS: [string, string][] = [
    ['ProgramDataFolder', 'Données du programme'],
    ['WebFolder', 'Dossier web'],
    ['ImageCacheFolder', 'Cache des images'],
    ['CacheFolder', 'Cache'],
    ['LogFolder', 'Journaux'],
    ['InternalMetadataFolder', 'Métadonnées'],
    ['TranscodingTempFolder', 'Transcodage'],
];
const gb = (n: number) => `${(n / 1e9).toFixed(1)} Go`;

function Bar(props: { folder: Folder }) {
    const total = () => props.folder.FreeSpace + props.folder.UsedSpace;
    const known = () => props.folder.FreeSpace >= 0 && props.folder.UsedSpace >= 0 && total() > 0;
    return (
        <div class="grid gap-1">
            <div class="h-1.5 rounded bg-white/10">
                <div class="h-1.5 rounded bg-accent" style={{ width: `${known() ? (props.folder.UsedSpace / total()) * 100 : 0}%` }} />
            </div>
            <p class="text-xs text-muted">{known() ? `${gb(props.folder.UsedSpace)} utilisés, ${gb(props.folder.FreeSpace)} libres` : 'Espace inconnu'}</p>
        </div>
    );
}

/** Folders of the server and of each library with their disk usage (`/System/Info/Storage`). */
export default function Storage() {
    const [info] = createResource(() => api<Info>('/System/Info/Storage'));
    const folders = () => LABELS.map(([key, label]) => [label, (info() as Info)?.[key] as Folder | undefined] as const).filter(([, f]) => f);
    const libraries = () => ((info()?.Libraries as { Id: string; Name: string; Folders: Folder[] }[]) ?? []);
    return (
        <section class="surface p-4 lg:col-span-2">
            <h2 class="section-title">Stockage</h2>
            <Alert text={info.error && message(info.error)} />
            <ul class="grid gap-4 md:grid-cols-2">
                <For each={info.error ? [] : folders()}>
                    {([label, f]) => (
                        <li class="grid gap-1 text-sm">
                            <p>{label}</p>
                            <p class="truncate text-muted">{f!.Path}</p>
                            <Bar folder={f!} />
                        </li>
                    )}
                </For>
                <For each={info.error ? [] : libraries()}>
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
