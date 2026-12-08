import { createSignal } from 'solid-js';
import { LiveTv_storeTunerHost } from '../../../../api/apis/LiveTv';
import type { TunerHostInfo } from '../../../../api/types.gen';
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
    const [error, setError] = createSignal<string | null>(null);

    const save = async () => {
        try {
            const body = { Id: props.tuner?.Id ?? undefined, Type: kind(), Url: url().trim(), FriendlyName: name().trim() || null, TunerCount: count() };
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
            <button type="button" class="primary self-start" data-nav onClick={save}>{t('common.save')}</button>
        </Dialog>
    );
}
