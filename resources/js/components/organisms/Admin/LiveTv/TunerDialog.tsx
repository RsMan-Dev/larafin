import { createSignal } from 'solid-js';
import { LiveTv_storeTunerHost } from '../../../../api/apis/LiveTv';
import type { TunerHostInfo } from '../../../../api/types.gen';
import CheckField from '../../../molecules/CheckField';
import TextField from '../../../molecules/TextField';
import Alert from '../../../atoms/Alert';
import { message } from '../../../../lib/errors';
import { t } from '../../../../lib/i18n';
import Dialog from '../../../molecules/Dialog';
import { pickFolder } from '../FolderBrowser';

const kinds = (): [string, string][] => [
    ['hdhomerun', 'HD Homerun'],
    ['m3u', t('adminui.tuner.m3u')],
];

/** Adds a tuner, or edits the one given; the server replaces a tuner that has the same id. */
export default function TunerDialog(props: { tuner: TunerHostInfo | null; onClose: () => void; onSaved: () => void }) {
    const [kind, setKind] = createSignal(props.tuner?.Type ?? 'hdhomerun');
    const [url, setUrl] = createSignal(props.tuner?.Url ?? '');
    const [name, setName] = createSignal(props.tuner?.FriendlyName ?? '');
    const [count, setCount] = createSignal(props.tuner?.TunerCount ?? 0);
    // Jellyfin's defaults for what the tuner leaves out.
    const [opts, setOpts] = createSignal({
        ImportFavoritesOnly: props.tuner?.ImportFavoritesOnly ?? false,
        AllowHWTranscoding: props.tuner?.AllowHWTranscoding ?? true,
        AllowFmp4TranscodingContainer: props.tuner?.AllowFmp4TranscodingContainer ?? false,
        AllowStreamSharing: props.tuner?.AllowStreamSharing ?? true,
        FallbackMaxStreamingBitrate: props.tuner?.FallbackMaxStreamingBitrate ?? 30_000_000,
        EnableStreamLooping: props.tuner?.EnableStreamLooping ?? false,
        IgnoreDts: props.tuner?.IgnoreDts ?? true,
        ReadAtNativeFramerate: props.tuner?.ReadAtNativeFramerate ?? false,
    });
    const [agent, setAgent] = createSignal(props.tuner?.UserAgent ?? '');
    const patch = (change: Partial<ReturnType<typeof opts>>) => setOpts({ ...opts(), ...change });
    const [error, setError] = createSignal<string | null>(null);

    const save = async () => {
        try {
            const body = { Id: props.tuner?.Id ?? undefined, Type: kind(), Url: url().trim(), FriendlyName: name().trim() || null, TunerCount: count(), UserAgent: agent().trim() || null, ...opts() };
            await LiveTv_storeTunerHost({ body });
            props.onSaved();
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <Dialog title={props.tuner ? t('adminui.tuner.titles.edit') : t('adminui.tuner.titles.add')} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <Alert text={error()} />
            <label class="stack text-sm text-muted">
                {t('adminui.tuner.type')}
                <select class="w-full" data-nav value={kind()} disabled={!!props.tuner} onChange={(e) => setKind(e.currentTarget.value)}>
                    {kinds().map(([value, label]) => (
                        <option value={value} selected={kind() === value}>
                            {label}
                        </option>
                    ))}
                </select>
            </label>
            <TextField label={kind() === 'hdhomerun' ? t('adminui.tuner.deviceAddress') : t('adminui.tuner.m3uAddress')} value={url()} onInput={setUrl} />
            {kind() === 'm3u' && (
                <button type="button" class="self-start" data-nav onClick={async () => {
                    const path = await pickFolder({ title: t('adminui.tuner.m3uFile'), includeFiles: true });
                    if (path) setUrl(path);
                }}>
                    {t('adminui.folder.browseServer')}
                </button>
            )}
            <TextField label={t('adminui.tuner.displayName')} value={name()} onInput={setName} />
            {kind() === 'm3u' && <TextField label={t('adminui.tuner.tunerCount')} type="number" min={0} value={count()} onInput={(v) => setCount(Number(v) || 0)} />}
            <TextField label={t('adminui.tuner.userAgent')} value={agent()} onInput={setAgent} />
            <TextField label={t('adminui.tuner.maxBitrate')} type="number" min={0} value={opts().FallbackMaxStreamingBitrate} onInput={(v) => patch({ FallbackMaxStreamingBitrate: Math.max(0, Number(v) || 0) })} />
            {kind() === 'hdhomerun' && <CheckField label={t('adminui.tuner.importFavoritesOnly')} checked={opts().ImportFavoritesOnly} onChange={(v) => patch({ ImportFavoritesOnly: v })} />}
            <CheckField label={t('adminui.tuner.readAtNativeFramerate')} help={t('adminui.tuner.readAtNativeFramerateHelp')} checked={opts().ReadAtNativeFramerate} onChange={(v) => patch({ ReadAtNativeFramerate: v })} />
            <CheckField label={t('adminui.tuner.enableStreamLooping')} help={t('adminui.tuner.enableStreamLoopingHelp')} checked={opts().EnableStreamLooping} onChange={(v) => patch({ EnableStreamLooping: v })} />
            <CheckField label={t('adminui.tuner.ignoreDts')} checked={opts().IgnoreDts} onChange={(v) => patch({ IgnoreDts: v })} />
            <CheckField label={t('adminui.tuner.allowStreamSharing')} checked={opts().AllowStreamSharing} onChange={(v) => patch({ AllowStreamSharing: v })} />
            <CheckField label={t('adminui.tuner.allowHwTranscoding')} checked={opts().AllowHWTranscoding} onChange={(v) => patch({ AllowHWTranscoding: v })} />
            <CheckField label={t('adminui.tuner.allowFmp4')} checked={opts().AllowFmp4TranscodingContainer} onChange={(v) => patch({ AllowFmp4TranscodingContainer: v })} />
            <button type="button" class="primary self-start" data-nav onClick={save}>{t('common.save')}</button>
        </Dialog>
    );
}
