import { createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Dashboard_encoding, Dashboard_show, Dashboard_update, Dashboard_updateEncoding } from '../../api/apis/Dashboard';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';
import SubTabs from '../../components/molecules/SubTabs';

type Tab = 'transcoding' | 'resume' | 'streaming' | 'trickplay';
const TABS = (): [Tab, string][] => [
    ['transcoding', t('admin.playback.tabs.transcoding')],
    ['resume', t('admin.playback.tabs.resume')],
    ['streaming', t('admin.playback.tabs.streaming')],
    ['trickplay', t('admin.playback.tabs.trickplay')],
];
const TRANSCODING = (): Field[] => [
    { key: '', label: t('admin.playback.sections.hardware'), kind: 'section' },
    {
        key: 'HardwareAccelerationType',
        label: t('admin.playback.hardwareAcceleration'),
        kind: 'select',
        options: [['none', t('admin.playback.noAcceleration')], ['vaapi', 'VAAPI'], ['qsv', 'Quick Sync (QSV)'], ['nvenc', 'NVENC'], ['amf', 'AMF'], ['videotoolbox', 'VideoToolbox'], ['rkmpp', 'Rockchip RKMPP']],
    },
    { key: 'EncodingThreadCount', label: t('admin.playback.threadCount'), kind: 'number' },
    { key: 'EnableHardwareEncoding', label: t('admin.playback.enableHardwareEncoding'), kind: 'bool' },
    { key: 'AllowHevcEncoding', label: t('admin.playback.allowHevc'), kind: 'bool' },
    { key: 'AllowAv1Encoding', label: t('admin.playback.allowAv1'), kind: 'bool' },
    { key: 'EnableTonemapping', label: t('admin.playback.tonemapping'), kind: 'bool' },
    { key: 'EnableSubtitleExtraction', label: t('admin.playback.subtitleExtraction'), kind: 'bool' },
    { key: 'EnableThrottling', label: t('admin.playback.throttling'), kind: 'bool' },
    { key: 'EnableSegmentDeletion', label: t('admin.playback.segmentDeletion'), kind: 'bool' },
    { key: '', label: t('admin.playback.sections.quality'), kind: 'section' },
    { key: 'H264Crf', label: t('admin.playback.h264Crf'), kind: 'number' },
    { key: 'H265Crf', label: t('admin.playback.h265Crf'), kind: 'number' },
    { key: 'EncoderPreset', label: t('admin.playback.encoderPreset'), kind: 'text', wide: true },
    { key: '', label: t('admin.playback.sections.throttling'), kind: 'section' },
    { key: 'ThrottleDelaySeconds', label: t('admin.playback.throttleDelay'), kind: 'number' },
    { key: 'SegmentKeepSeconds', label: t('admin.playback.segmentKeep'), kind: 'number' },
    { key: '', label: t('admin.playback.sections.files'), kind: 'section' },
    { key: 'TranscodingTempPath', label: t('admin.playback.tempPath'), kind: 'text', wide: true },
];
const RESUME = (): Field[] => [
    { key: 'MinResumePct', label: t('admin.playback.minResumePct'), kind: 'number' },
    { key: 'MaxResumePct', label: t('admin.playback.maxResumePct'), kind: 'number' },
    { key: 'MinResumeDurationSeconds', label: t('admin.playback.minResumeDuration'), kind: 'number', wide: true },
];
const STREAMING = (): Field[] => [
    { key: 'RemoteClientBitrateLimit', label: t('admin.playback.remoteBitrate'), kind: 'number', wide: true },
];
const TRICKPLAY = (): Field[] => [
    { key: 'EnableHwAcceleration', label: t('admin.playback.trickHwAcceleration'), kind: 'bool' },
    { key: 'EnableHwEncoding', label: t('admin.playback.trickHwEncoding'), kind: 'bool' },
    { key: 'EnableKeyFrameOnlyExtraction', label: t('admin.playback.keyFramesOnly'), kind: 'bool' },
    {
        key: 'ScanBehavior',
        label: t('admin.playback.scanBehavior'),
        kind: 'select',
        options: [['NonBlocking', t('admin.playback.nonBlocking')], ['Blocking', t('admin.playback.blocking')]],
    },
    {
        key: 'ProcessPriority',
        label: t('admin.playback.processPriority'),
        kind: 'select',
        options: [['Idle', t('admin.playback.priorityIdle')], ['BelowNormal', t('admin.playback.priorityBelowNormal')], ['Normal', t('admin.playback.priorityNormal')], ['AboveNormal', t('admin.playback.priorityAboveNormal')], ['High', t('admin.playback.priorityHigh')]],
    },
    { key: 'Interval', label: t('admin.playback.interval'), kind: 'number' },
    { key: 'ProcessThreads', label: t('admin.playback.processThreads'), kind: 'number' },
    { key: 'TileWidth', label: t('admin.playback.tileWidth'), kind: 'number' },
    { key: 'TileHeight', label: t('admin.playback.tileHeight'), kind: 'number' },
    { key: 'Qscale', label: t('admin.playback.qscale'), kind: 'number' },
    { key: 'JpegQuality', label: t('admin.playback.jpegQuality'), kind: 'number' },
    { key: 'WidthResolutions', label: t('admin.playback.widths'), kind: 'nums' },
];

/** Playback: transcoding, resume, streaming and trickplay settings, each saved on its own. */
export default function Playback() {
    const [tab, setTab] = createSignal<Tab>('transcoding');
    const [system, { mutate: setSystem }] = createResource(() => Dashboard_show());
    const [encoding, { mutate: setEncoding }] = createResource(() => Dashboard_encoding());
    return (
        <AdminLayout section="playback" title={t('admin.playback.title')}>
            <div class="grid gap-6">
                <SubTabs tabs={TABS()} current={tab()} pick={setTab} />
                {tab() === 'transcoding' && <ConfigForm value={loaded(encoding)} error={encoding.error} fields={TRANSCODING()} save={(d) => Dashboard_updateEncoding({ body: d })} onSaved={setEncoding} />}
                {tab() === 'resume' && <ConfigForm value={loaded(system)} error={system.error} fields={RESUME()} save={(d) => Dashboard_update({ body: d })} onSaved={setSystem} />}
                {tab() === 'streaming' && <ConfigForm value={loaded(system)} error={system.error} fields={STREAMING()} save={(d) => Dashboard_update({ body: d })} onSaved={setSystem} />}
                {tab() === 'trickplay' && <ConfigForm sub="TrickplayOptions" value={loaded(system)} error={system.error} fields={TRICKPLAY()} save={(d) => Dashboard_update({ body: d })} onSaved={setSystem} />}
            </div>
        </AdminLayout>
    );
}
