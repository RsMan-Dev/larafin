import { For, Show, createResource, createSignal } from 'solid-js';
import { api, userId } from '../../../lib/api';
import type { BaseItem } from '../../../types';
import { Subtitles_destroy, Subtitles_downloadRemote, Subtitles_upload } from '../../../api/apis/Subtitles';
import { Localization_cultures } from '../../../api/apis/Localization';
import type { Culture } from '../../../api/types.gen';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import SelectField from '../../molecules/SelectField';
import type { EditorProps } from './Dialog';

type Stream = NonNullable<BaseItem['MediaStreams']>[number] & { IsExternal?: boolean; Path?: string; IsForced?: boolean };
type Found = {
    Id: string;
    ProviderName: string;
    Name: string;
    Format?: string;
    Author?: string;
    DownloadCount?: number;
    IsHashMatch?: boolean;
    ThreeLetterISOLanguageName?: string;
};

const base64 = (file: File) =>
    new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result).split(',')[1] ?? '');
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
    });

export default function Subtitles(props: EditorProps) {
    const id = props.item.Id;
    const [item, { refetch }] = createResource(() => api<BaseItem>(`/Users/${userId()}/Items/${id}`));
    const [cultures] = createResource(() => Localization_cultures());
    const [language, setLanguage] = createSignal('fre');
    const [found, setFound] = createSignal<Found[] | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [busy, setBusy] = createSignal(false);
    const streams = () => (item()?.MediaStreams ?? []).filter((s) => s.Type === 'Subtitle') as Stream[];
    const options = () => (cultures() ?? []).map((c): [string, string] => [c.ThreeLetterISOLanguageName, c.DisplayName]);

    const run = async (work: () => Promise<unknown>, changed = true) => {
        setBusy(true);
        setError(null);
        try {
            await work();
            if (changed) {
                props.onChange();
                await refetch();
            }
        } catch (e) {
            setError(`Échec (${(e as Error).message}).`);
        } finally {
            setBusy(false);
        }
    };
    const search = () =>
        run(async () => setFound(await api<Found[]>(`/Items/${id}/RemoteSearch/Subtitles/${language()}`)), false);
    const download = (s: Found) =>
        run(() => Subtitles_downloadRemote({ path: { id, language: s.Id } }));
    const remove = (s: Stream) => run(() => Subtitles_destroy({ path: { id, index: s.Index } }));
    const upload = (file: File) =>
        run(async () =>
            Subtitles_upload({
                path: { id },
                body: {
                    Language: language(),
                    Format: file.name.split('.').pop()?.toLowerCase() ?? 'srt',
                    IsForced: false,
                    IsHearingImpaired: false,
                    Data: await base64(file),
                },
            }),
        );

    return (
        <Dialog title={`Sous-titres : ${props.item.Name}`} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>Fermer</button>}>
            <Alert text={error()} />
            <Show when={item.loading}>
                <p class="text-soft">Chargement…</p>
            </Show>
            <ul>
                <For each={streams()}>
                    {(s) => (
                        <li class="surface flex items-center justify-between px-3 py-2">
                            <span class="min-w-0">
                                <span class="block truncate">{s.DisplayTitle ?? s.Language ?? `Piste ${s.Index}`}</span>
                                <span class="block truncate text-xs text-muted">{s.IsExternal ? (s.Path ?? 'Externe') : 'Intégré au fichier'}</span>
                            </span>
                            <Show when={s.IsExternal}>
                                <button type="button" class="danger" data-nav disabled={busy()} onClick={() => void remove(s)}>
                                    Supprimer
                                </button>
                            </Show>
                        </li>
                    )}
                </For>
            </ul>
            <Show when={!item.loading && streams().length === 0}>
                <p class="text-soft">Aucun sous-titre.</p>
            </Show>
            <div class="flex items-end space-x-2">
                <SelectField label="Langue" value={language()} options={options()} onChange={setLanguage} />
                <button type="button" class="primary" data-nav disabled={busy()} onClick={() => void search()}>
                    Rechercher
                </button>
                <label class="btn" tabindex="0" data-nav>
                    Envoyer un fichier
                    <input
                        type="file"
                        accept=".srt,.vtt,.ass,.ssa,.sub"
                        class="hidden"
                        onChange={(e) => {
                            const file = e.currentTarget.files?.[0];
                            if (file) void upload(file);
                            e.currentTarget.value = '';
                        }}
                    />
                </label>
            </div>
            <Show when={found()?.length === 0}>
                <p class="text-soft">Aucun sous-titre trouvé.</p>
            </Show>
            <ul>
                <For each={found() ?? []}>
                    {(s) => (
                        <li class="surface flex items-center justify-between px-3 py-2">
                            <span class="min-w-0">
                                <span class="block truncate">{s.Name}</span>
                                <span class="block text-xs text-muted">
                                    {s.ProviderName} · {s.Format} · {s.Author} {s.IsHashMatch ? '· correspondance exacte' : ''}
                                </span>
                            </span>
                            <button type="button" data-nav disabled={busy()} onClick={() => void download(s)}>
                                Télécharger
                            </button>
                        </li>
                    )}
                </For>
            </ul>
        </Dialog>
    );
}
