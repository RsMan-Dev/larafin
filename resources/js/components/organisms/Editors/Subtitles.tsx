import { For, createResource, createSignal } from 'solid-js';
import { userId } from '../../../lib/api';
import { Items_showForUser } from '../../../api/apis/Items';
import { Subtitles_destroy, Subtitles_downloadRemote, Subtitles_searchRemote, Subtitles_upload } from '../../../api/apis/Subtitles';
import type { RemoteSubtitle } from '../../../api/types.gen';
import { Localization_cultures } from '../../../api/apis/Localization';
import { base64 } from '../../../lib/files';
import { message } from '../../../lib/errors';
import Alert from '../../atoms/Alert';
import Icon from '../../atoms/Icon';
import Dialog from '../../molecules/Dialog';
import SelectField from '../../molecules/SelectField';
import type { EditorProps } from './Dialog';
import { t } from '../../../lib/i18n';

export default function Subtitles(props: EditorProps) {
    const id = props.item.Id;
    const [item, { refetch }] = createResource(() => Items_showForUser({ path: { userId: userId(), itemId: id } }));
    const [cultures] = createResource(() => Localization_cultures());
    const [language, setLanguage] = createSignal('fre');
    const [results, setResults] = createSignal<RemoteSubtitle[] | null>(null);
    const [downloading, setDownloading] = createSignal<string | null>(null);
    const [downloaded, setDownloaded] = createSignal<string[]>([]);
    const [error, setError] = createSignal<string | null>(null);
    const [busy, setBusy] = createSignal(false);
    const streams = () => {
        const i = item();
        return (i && 'MediaStreams' in i ? (i.MediaStreams ?? []) : []).filter((s) => s.Type === 'Subtitle');
    };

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
            setError(t('item.editor.subtitles.failed', { message: message(e) }));
        } finally {
            setBusy(false);
        }
    };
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
    const download = (s: RemoteSubtitle) =>
        run(async () => {
            setDownloading(s.Id);
            try {
                await Subtitles_downloadRemote({ path: { itemId: id, language: s.Id } });
                setDownloaded((d) => [...d, s.Id]);
            } finally {
                setDownloading(null);
            }
        });

    return (
        <Dialog title={t('item.editor.subtitles.title', { name: props.item.Name })} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <Alert text={error()} />
            {item.loading && <p class="text-soft">{t('common.loading')}</p>}
            <ul>
                <For each={streams()}>
                    {(s) => (
                        <li class="surface flex items-center justify-between px-3 py-2">
                            <span class="min-w-0">
                                <span class="block truncate">{s.DisplayTitle ?? s.Language ?? t('item.editor.subtitles.track', { index: s.Index ?? '' })}</span>
                                <span class="block truncate text-xs text-muted">{s.IsExternal ? (s.Path ?? t('item.editor.subtitles.external')) : t('item.editor.subtitles.embedded')}</span>
                            </span>
                            {s.IsExternal && (
                                <button type="button" class="danger" data-nav disabled={busy()} onClick={() => void run(() => Subtitles_destroy({ path: { itemId: id, index: s.Index ?? 0 } }))}>
                                    {t('common.delete')}
                                </button>
                            )}
                        </li>
                    )}
                </For>
            </ul>
            {!item.loading && streams().length === 0 && <p class="text-soft">{t('item.editor.subtitles.none')}</p>}
            <div class="flex items-end space-x-2">
                <SelectField label={t('item.editor.subtitles.language')}value={language()} options={(cultures() ?? []).map((c): [string, string] => [c.ThreeLetterISOLanguageName, c.DisplayName])} onChange={setLanguage} />
                <button
                    type="button"
                    class="primary"
                    data-nav
                    disabled={busy()}
                    onClick={() => void run(async () => {
                        setDownloaded([]);
                        setResults(await Subtitles_searchRemote({ path: { itemId: id, language: language() } }));
                    }, false)}
                >
                    {t('common.search')}
                </button>
                <label class="btn" tabindex="0" data-nav>
                    {t('item.editor.subtitles.upload')}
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
            <ul class="max-h-60 overflow-auto">
                <For each={results() ?? []}>
                    {(r) => (
                        <li class="surface flex items-center justify-between space-x-2 px-3 py-2">
                            <span class="min-w-0">
                                <span class="block">{r.Name}</span>
                                <span class="block text-xs text-muted">
                                    {r.ProviderName} · {r.Format.toUpperCase()}
                                    {r.HearingImpaired && ` · ${t('item.editor.subtitles.hearingImpaired')}`}
                                </span>
                            </span>
                            {downloaded().includes(r.Id) ? (
                                <Icon name="check" />
                            ) : (
                                <button
                                    type="button"
                                    class="primary"
                                    data-nav
                                    disabled={downloading() === r.Id}
                                    aria-label={t('item.editor.subtitles.downloadNamed', { name: r.Name })}
                                    onClick={() => void download(r)}
                                >
                                    {t('item.editor.subtitles.download')}
                                </button>
                            )}
                        </li>
                    )}
                </For>
            </ul>
            {results()?.length === 0 && <p class="text-soft">{t('item.editor.subtitles.notFound')}</p>}
        </Dialog>
    );
}
