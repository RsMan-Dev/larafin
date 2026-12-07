import { createResource, createSignal } from 'solid-js';
import { Dashboard_liveTv, Dashboard_updateLiveTv } from '../../api/apis/Dashboard';
import type { LiveTvOptions } from '../../api/types.gen';
import AdminLayout from '../../components/templates/AdminLayout';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import TextField from '../../components/molecules/TextField';
import CheckField from '../../components/molecules/CheckField';
import Toast, { flash } from '../../components/atoms/Toast';
import { pickFolder } from '../../components/organisms/Admin/FolderBrowser';

type Config = Record<string, unknown>;
const PATHS: [keyof LiveTvOptions, string][] = [
    ['RecordingPath', 'Dossier des enregistrements'],
    ['MovieRecordingPath', 'Dossier des films (facultatif)'],
    ['SeriesRecordingPath', 'Dossier des séries (facultatif)'],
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
            flash(setToast, 'Enregistré');
        } catch (e) {
            setError(message(e));
        }
    };

    return (
        <AdminLayout section="livetv-dvr" title="Enregistrements">
            <div class="grid max-w-xl gap-4">
                <Alert text={error() ?? (config.error ? message(config.error) : null)} />
                {PATHS.map(([key, label]) => (
                    <div class="flex items-end space-x-2">
                        <div class="grow">
                            <TextField label={label} value={text(key)} onInput={(v) => set(key, v)} />
                        </div>
                        <button
                            type="button"
                            data-nav
                            onClick={async () => {
                                const path = await pickFolder({ title: 'Dossier sur le serveur', initialPath: text(key) });
                                if (path) set(key, path);
                            }}
                        >
                            Parcourir
                        </button>
                    </div>
                ))}
                <TextField label="Marge avant (secondes)" type="number" min={0} value={text('PrePaddingSeconds')} onInput={(v) => set('PrePaddingSeconds', Number(v) || 0)} />
                <TextField label="Marge après (secondes)" type="number" min={0} value={text('PostPaddingSeconds')} onInput={(v) => set('PostPaddingSeconds', Number(v) || 0)} />
                <CheckField label="Créer des sous-dossiers par émission" checked={flag('EnableRecordingSubfolders', false)} onChange={(v) => set('EnableRecordingSubfolders', v)} />
                <CheckField label="Enregistrer les métadonnées NFO" checked={flag('SaveRecordingNFO')} onChange={(v) => set('SaveRecordingNFO', v)} />
                <CheckField label="Enregistrer les images" checked={flag('SaveRecordingImages')} onChange={(v) => set('SaveRecordingImages', v)} />
                <button type="button" class="primary self-start" data-nav onClick={save}>Enregistrer</button>
            </div>
            <Toast text={toast()} />
        </AdminLayout>
    );
}
