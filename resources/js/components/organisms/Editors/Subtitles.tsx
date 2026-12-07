import { For, Show, createResource, createSignal } from 'solid-js';
import { userId } from '../../../lib/api';
import { Items_showForUser } from '../../../api/apis/Items';
import { Subtitles_destroy, Subtitles_searchRemote, Subtitles_upload } from '../../../api/apis/Subtitles';
import { Localization_cultures } from '../../../api/apis/Localization';
import type { MediaStreamJson } from '../../../api/types.gen';
import { base64 } from '../../../lib/files';
import { message } from '../../../lib/errors';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import SelectField from '../../molecules/SelectField';
import type { EditorProps } from './Dialog';

export default function Subtitles(props: EditorProps) {
    const id = props.item.Id;
    const [item, { refetch }] = createResource(() => Items_showForUser({ path: { userId: userId(), itemId: id } }));
    const [cultures] = createResource(() => Localization_cultures());
    const [language, setLanguage] = createSignal('fre');
    const [found, setFound] = createSignal<number | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [busy, setBusy] = createSignal(false);
    const streams = () => {
        const i = item();
        return (i && 'MediaStreams' in i ? (i.MediaStreams ?? []) : []).filter((s) => s.Type === 'Subtitle');
    };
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
            setError(`Échec (${message(e)}).`);
        } finally {
            setBusy(false);
        }
    };
    const search = () =>
        run(async () => setFound((await Subtitles_searchRemote({ path: { itemId: id, language: language() } })).length), false);
    const remove = (s: MediaStreamJson) => run(() => Subtitles_destroy({ path: { itemId: id, index: s.Index ?? 0 } }));
    const upload = (file: File) =>
        run(async () =>
            Subtitles_upload({
                path: { itemId: id },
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
            <Show when={found() === 0}>
                <p class="text-soft">Aucun sous-titre trouvé.</p>
            </Show>
        </Dialog>
    );
}
