import { Show, createResource, createSignal } from 'solid-js';
import { Browse_emptyListAudioByItemIdRemoteSearchLyrics } from '../../../api/apis/Browse';
import { Music_destroy, Music_lyrics, Music_store } from '../../../api/apis/Music';
import type { Lyrics as Lines } from '../../../api/types.gen';
import { message } from '../../../lib/errors';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import type { EditorProps } from './Dialog';

const text = (l?: Lines) => (l?.Lyrics ?? []).map((x) => x.Text ?? '').join('\n');

export default function Lyrics(props: EditorProps) {
    const id = props.item.Id;
    // A 404 means the track has no lyrics yet.
    const [current, { refetch }] = createResource(() => Music_lyrics({ path: { itemId: id } }).catch(() => null));
    const [found, setFound] = createSignal<number | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [busy, setBusy] = createSignal(false);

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

    return (
        <Dialog title={`Paroles : ${props.item.Name}`} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>Fermer</button>}>
            <Alert text={error()} />
            <Show when={current.loading}>
                <p class="text-soft">Chargement…</p>
            </Show>
            <Show when={!current.loading}>
                <Show when={current()} fallback={<p class="text-soft">Aucune parole.</p>}>
                    {(l) => (
                        <>
                            <pre class="max-h-60 overflow-y-auto rounded bg-raised p-3 text-sm whitespace-pre-wrap">{text(l())}</pre>
                            <button type="button" class="danger" data-nav disabled={busy()} onClick={() => void run(() => Music_destroy({ path: { itemId: id } }))}>
                                Supprimer
                            </button>
                        </>
                    )}
                </Show>
            </Show>
            <div class="flex space-x-2">
                <button
                    type="button"
                    class="primary"
                    data-nav
                    disabled={busy()}
                    onClick={() => void run(async () => setFound((await Browse_emptyListAudioByItemIdRemoteSearchLyrics({ path: { itemId: id } })).length), false)}
                >
                    Rechercher
                </button>
                <label class="btn" tabindex="0" data-nav>
                    Envoyer un fichier
                    <input
                        type="file"
                        accept=".lrc,.txt"
                        class="hidden"
                        onChange={(e) => {
                            const file = e.currentTarget.files?.[0];
                            if (file)
                                void run(async () =>
                                    Music_store({ path: { itemId: id }, query: { fileName: file.name }, body: await file.text() }),
                                );
                            e.currentTarget.value = '';
                        }}
                    />
                </label>
            </div>
            <Show when={found() === 0}>
                <p class="text-soft">Aucune parole trouvée.</p>
            </Show>
        </Dialog>
    );
}
