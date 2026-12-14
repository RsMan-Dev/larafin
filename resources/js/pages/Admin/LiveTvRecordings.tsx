import { createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_liveTv, Dashboard_updateLiveTv } from '../../api/apis/Dashboard';
import type { LiveTvOptions } from '../../api/types.gen';
import AdminLayout from '../../components/templates/AdminLayout';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import CheckField from '../../components/molecules/CheckField';
import Toast, { flash } from '../../components/atoms/Toast';
import { pickFolder } from '../../components/organisms/Admin/FolderBrowser';

type Config = Record<string, unknown>;
const PATHS: [keyof LiveTvOptions, string][] = [
    ['RecordingPath', 'admin.liveTvRecordings.recordingFolder'],
    ['MovieRecordingPath', 'admin.liveTvRecordings.movieFolder'],
    ['SeriesRecordingPath', 'admin.liveTvRecordings.seriesFolder'],
];

/** DVR settings: folders, margins and what is saved beside a recording. The whole document is posted back so tuners and guides survive. */
export default function LiveTvRecordings() {
    const [config] = createResource(() => Dashboard_liveTv());
    const [edits, setEdits] = createSignal<Config>({});
    const [error, setError] = createSignal<string | null>(null);
    const [toast, setToast] = createSignal<string | null>(null);
    const text = (key: keyof LiveTvOptions) => String((key in edits() ? edits()[key] : config()?.[key]) ?? '');
    const flag = (key: keyof LiveTvOptions, fallback = true) => Boolean(key in edits() ? edits()[key] : (config()?.[key] ?? fallback));
    const set = (key: keyof LiveTvOptions, value: unknown) => setEdits({ ...edits(), [key]: value });

    const save = async () => {
        try {
            await Dashboard_updateLiveTv({ body: { ...config(), ...edits() } });
            flash(setToast, t('common.saved'));
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <AdminLayout section="livetv-dvr" title={t('admin.liveTvRecordings.title')}>
            <div class="form-grid max-w-3xl">
                <Alert text={error() ?? (config.error ? message(config.error) : null)} />
                {PATHS.map(([key, label]) => (
                    <div class="wide flex items-end space-x-2">
                        <label class="form-field grow">
                            {t(label)}
                            <input value={text(key)} data-nav onInput={(e) => set(key, e.currentTarget.value)} />
                        </label>
                        <button
                            type="button"
                            data-nav
                            onClick={async () => {
                                const path = await pickFolder({ title: t('admin.liveTvRecordings.pickTitle'), initialPath: text(key) });
                                if (path) set(key, path);
                            }}
                        >
                            {t('admin.liveTvRecordings.browse')}
                        </button>
                    </div>
                ))}
                <label class="form-field">
                    {t('admin.liveTvRecordings.prePadding')}
                    <input type="number" min={0} value={text('PrePaddingSeconds')} data-nav onInput={(e) => set('PrePaddingSeconds', Number(e.currentTarget.value) || 0)} />
                </label>
                <label class="form-field">
                    {t('admin.liveTvRecordings.postPadding')}
                    <input type="number" min={0} value={text('PostPaddingSeconds')} data-nav onInput={(e) => set('PostPaddingSeconds', Number(e.currentTarget.value) || 0)} />
                </label>
                <div class="form-checks">
                    <CheckField label={t('admin.liveTvRecordings.subfolders')} checked={flag('EnableRecordingSubfolders', false)} onChange={(v) => set('EnableRecordingSubfolders', v)} />
                    <CheckField label={t('admin.liveTvRecordings.nfo')} checked={flag('SaveRecordingNFO')} onChange={(v) => set('SaveRecordingNFO', v)} />
                    <CheckField label={t('admin.liveTvRecordings.images')} checked={flag('SaveRecordingImages')} onChange={(v) => set('SaveRecordingImages', v)} />
                </div>
                <div class="form-actions">
                    <button type="button" class="primary" data-nav onClick={save}>{t('common.save')}</button>
                </div>
            </div>
            <Toast text={toast()} />
        </AdminLayout>
    );
}
