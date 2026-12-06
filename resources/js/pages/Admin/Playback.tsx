import { Show, createResource, createSignal } from 'solid-js';
import { Dashboard_encoding, Dashboard_show, Dashboard_update, Dashboard_updateEncoding } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';
import SubTabs from '../../components/molecules/SubTabs';

type Tab = 'transcoding' | 'resume' | 'streaming' | 'trickplay';
const TABS: [Tab, string][] = [
    ['transcoding', 'Transcodage'],
    ['resume', 'Reprise'],
    ['streaming', 'Streaming'],
    ['trickplay', 'Trickplay'],
];
const TRANSCODING: Field[] = [
    {
        key: 'HardwareAccelerationType',
        label: 'Accélération matérielle',
        kind: 'select',
        options: [['none', 'Aucune'], ['vaapi', 'VAAPI'], ['qsv', 'Quick Sync (QSV)'], ['nvenc', 'NVENC'], ['amf', 'AMF'], ['videotoolbox', 'VideoToolbox'], ['rkmpp', 'Rockchip RKMPP']],
    },
    { key: 'EnableHardwareEncoding', label: 'Activer l’encodage matériel', kind: 'bool' },
    { key: 'EncodingThreadCount', label: 'Nombre de threads d’encodage (-1 = automatique)', kind: 'number' },
    { key: 'EncoderPreset', label: 'Préréglage de l’encodeur', kind: 'text' },
    { key: 'H264Crf', label: 'CRF H.264', kind: 'number' },
    { key: 'H265Crf', label: 'CRF H.265', kind: 'number' },
    { key: 'AllowHevcEncoding', label: 'Autoriser l’encodage HEVC', kind: 'bool' },
    { key: 'AllowAv1Encoding', label: 'Autoriser l’encodage AV1', kind: 'bool' },
    { key: 'EnableTonemapping', label: 'Activer le tone mapping', kind: 'bool' },
    { key: 'EnableSubtitleExtraction', label: 'Activer l’extraction des sous-titres', kind: 'bool' },
    { key: 'EnableThrottling', label: 'Activer la limitation du transcodage', kind: 'bool' },
    { key: 'ThrottleDelaySeconds', label: 'Délai de limitation en secondes', kind: 'number' },
    { key: 'EnableSegmentDeletion', label: 'Supprimer les segments anciens', kind: 'bool' },
    { key: 'SegmentKeepSeconds', label: 'Durée de conservation des segments en secondes', kind: 'number' },
    { key: 'TranscodingTempPath', label: 'Dossier temporaire du transcodage', kind: 'text' },
];
const RESUME: Field[] = [
    { key: 'MinResumePct', label: 'Pourcentage minimal pour enregistrer la reprise', kind: 'number' },
    { key: 'MaxResumePct', label: 'Pourcentage maximal pour enregistrer la reprise', kind: 'number' },
    { key: 'MinResumeDurationSeconds', label: 'Durée minimale pour enregistrer la reprise en secondes', kind: 'number' },
];
const STREAMING: Field[] = [
    { key: 'RemoteClientBitrateLimit', label: 'Débit maximal pour les clients distants en bit/s (0 = aucune limite)', kind: 'number' },
];
const TRICKPLAY: Field[] = [
    { key: 'EnableHwAcceleration', label: 'Accélération matérielle pour la génération', kind: 'bool' },
    { key: 'EnableHwEncoding', label: 'Encodage matériel pour la génération', kind: 'bool' },
    { key: 'EnableKeyFrameOnlyExtraction', label: 'Extraire uniquement les images clés', kind: 'bool' },
    {
        key: 'ScanBehavior',
        label: 'Comportement pendant l’analyse',
        kind: 'select',
        options: [['NonBlocking', 'Non bloquant'], ['Blocking', 'Bloquant']],
    },
    {
        key: 'ProcessPriority',
        label: 'Priorité du processus',
        kind: 'select',
        options: [['Idle', 'Inactive'], ['BelowNormal', 'Inférieure à la normale'], ['Normal', 'Normale'], ['AboveNormal', 'Supérieure à la normale'], ['High', 'Haute']],
    },
    { key: 'Interval', label: 'Intervalle entre deux images en millisecondes', kind: 'number' },
    { key: 'WidthResolutions', label: 'Largeurs des images (séparées par des virgules)', kind: 'nums' },
    { key: 'TileWidth', label: 'Images par ligne de la mosaïque', kind: 'number' },
    { key: 'TileHeight', label: 'Lignes de la mosaïque', kind: 'number' },
    { key: 'Qscale', label: 'Qualité FFmpeg', kind: 'number' },
    { key: 'JpegQuality', label: 'Qualité JPEG', kind: 'number' },
    { key: 'ProcessThreads', label: 'Threads de génération', kind: 'number' },
];

/** Playback: transcoding, resume, streaming and trickplay settings, each saved on its own. */
export default function Playback() {
    const [tab, setTab] = createSignal<Tab>('transcoding');
    const [system, { mutate: setSystem }] = createResource(() => Dashboard_show());
    const [encoding, { mutate: setEncoding }] = createResource(() => Dashboard_encoding());
    return (
        <AdminLayout section="playback" title="Lecture">
            <div class="grid gap-6">
                <SubTabs tabs={TABS} current={tab()} pick={setTab} />
                <Show when={tab() === 'transcoding'}>
                    <ConfigForm value={loaded(encoding)} error={encoding.error} fields={TRANSCODING} save={(d) => Dashboard_updateEncoding({ body: d })} onSaved={(n) => setEncoding(n)} />
                </Show>
                <Show when={tab() === 'resume'}>
                    <ConfigForm value={loaded(system)} error={system.error} fields={RESUME} save={(d) => Dashboard_update({ body: d })} onSaved={(n) => setSystem(n)} />
                </Show>
                <Show when={tab() === 'streaming'}>
                    <ConfigForm value={loaded(system)} error={system.error} fields={STREAMING} save={(d) => Dashboard_update({ body: d })} onSaved={(n) => setSystem(n)} />
                </Show>
                <Show when={tab() === 'trickplay'}>
                    <ConfigForm sub="TrickplayOptions" value={loaded(system)} error={system.error} fields={TRICKPLAY} save={(d) => Dashboard_update({ body: d })} onSaved={(n) => setSystem(n)} />
                </Show>
            </div>
        </AdminLayout>
    );
}
