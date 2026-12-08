import { Show, createResource, createSignal } from 'solid-js';
import { Browse_emptyListAudioByItemIdRemoteSearchLyrics } from '../../../api/apis/Browse';
import { Music_destroy, Music_lyrics, Music_store } from '../../../api/apis/Music';
import { message } from '../../../lib/errors';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import type { EditorProps } from './Dialog';
import { t } from '../../../lib/i18n';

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
            setError(t('item.editor.lyrics.failed', { message: message(e) }));
        } finally {
            setBusy(false);
        }
    };

    return (
        <Dialog title={t('item.editor.lyrics.title', { name: props.item.Name })} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <Alert text={error()} />
            {current.loading && <p class="text-soft">{t('common.loading')}</p>}
            {!current.loading && (
                <Show when={current()} fallback={<p class="text-soft">{t('item.editor.lyrics.none')}</p>}>
                    {(l) => (
                        <>
                            <pre class="max-h-60 overflow-y-auto rounded bg-raised p-3 text-sm whitespace-pre-wrap">{(l().Lyrics ?? []).map((x) => x.Text ?? '').join('\n')}</pre>
                            <button type="button" class="danger" data-nav disabled={busy()} onClick={() => void run(() => Music_destroy({ path: { itemId: id } }))}>
                                {t('common.delete')}
                            </button>
                        </>
                    )}
                </Show>
            )}
            <div class="flex space-x-2">
                <button
                    type="button"
                    class="primary"
                    data-nav
                    disabled={busy()}
                    onClick={() => void run(async () => setFound((await Browse_emptyListAudioByItemIdRemoteSearchLyrics({ path: { itemId: id } })).length), false)}
                >
                    {t('common.search')}
                </button>
                <label class="btn" tabindex="0" data-nav>
                    {t('item.editor.lyrics.upload')}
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
            {found() === 0 && <p class="text-soft">{t('item.editor.lyrics.notFound')}</p>}
        </Dialog>
    );
}
