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
        label: t('admin.playback.hardwareAcceleration'), hint: t('admin.playback.hardwareAccelerationHelp'),
        kind: 'select',
        options: [['none', t('admin.playback.noAcceleration')], ['vaapi', 'VAAPI'], ['qsv', 'Quick Sync (QSV)'], ['nvenc', 'NVENC'], ['amf', 'AMF'], ['videotoolbox', 'VideoToolbox'], ['rkmpp', 'Rockchip RKMPP']],
    },
    { key: 'EncodingThreadCount', label: t('admin.playback.threadCount'), hint: t('admin.playback.threadCountHelp'), kind: 'number', empty: -1, placeholder: t('admin.automatic') },
    { key: 'EnableHardwareEncoding', label: t('admin.playback.enableHardwareEncoding'), hint: t('admin.playback.enableHardwareEncodingHelp'), kind: 'bool' },
    { key: 'AllowHevcEncoding', label: t('admin.playback.allowHevc'), hint: t('admin.playback.allowHevcHelp'), kind: 'bool' },
    { key: 'AllowAv1Encoding', label: t('admin.playback.allowAv1'), hint: t('admin.playback.allowAv1Help'), kind: 'bool' },
    { key: 'EnableTonemapping', label: t('admin.playback.tonemapping'), hint: t('admin.playback.tonemappingHelp'), kind: 'bool' },
    { key: 'EnableSubtitleExtraction', label: t('admin.playback.subtitleExtraction'), hint: t('admin.playback.subtitleExtractionHelp'), kind: 'bool' },
    { key: 'EnableThrottling', label: t('admin.playback.throttling'), hint: t('admin.playback.throttlingHelp'), kind: 'bool' },
    { key: 'EnableSegmentDeletion', label: t('admin.playback.segmentDeletion'), hint: t('admin.playback.segmentDeletionHelp'), kind: 'bool' },
    { key: '', label: t('admin.playback.sections.quality'), kind: 'section' },
    { key: 'H264Crf', label: t('admin.playback.h264Crf'), hint: t('admin.playback.h264CrfHelp'), kind: 'number' },
    { key: 'H265Crf', label: t('admin.playback.h265Crf'), hint: t('admin.playback.h265CrfHelp'), kind: 'number' },
    { key: 'EncoderPreset', label: t('admin.playback.encoderPreset'), hint: t('admin.playback.encoderPresetHelp'), kind: 'text', wide: true },
    { key: '', label: t('admin.playback.sections.throttling'), kind: 'section' },
    { key: 'ThrottleDelaySeconds', label: t('admin.playback.throttleDelay'), hint: t('admin.playback.throttleDelayHelp'), kind: 'number' },
    { key: 'SegmentKeepSeconds', label: t('admin.playback.segmentKeep'), hint: t('admin.playback.segmentKeepHelp'), kind: 'number' },
    { key: '', label: t('admin.playback.sections.files'), kind: 'section' },
    { key: 'TranscodingTempPath', label: t('admin.playback.tempPath'), hint: t('admin.playback.tempPathHelp'), kind: 'text', wide: true },
];
const RESUME = (): Field[] => [
    { key: 'MinResumePct', label: t('admin.playback.minResumePct'), hint: t('admin.playback.minResumePctHelp'), kind: 'number' },
    { key: 'MaxResumePct', label: t('admin.playback.maxResumePct'), hint: t('admin.playback.maxResumePctHelp'), kind: 'number' },
    { key: 'MinResumeDurationSeconds', label: t('admin.playback.minResumeDuration'), hint: t('admin.playback.minResumeDurationHelp'), kind: 'number', wide: true },
];
const STREAMING = (): Field[] => [
    { key: 'RemoteClientBitrateLimit', label: t('admin.playback.remoteBitrate'), hint: t('admin.playback.remoteBitrateHelp'), kind: 'number', wide: true, empty: 0, placeholder: t('admin.unlimited') },
];
const TRICKPLAY = (): Field[] => [
    { key: 'EnableHwAcceleration', label: t('admin.playback.trickHwAcceleration'), hint: t('admin.playback.trickHwAccelerationHelp'), kind: 'bool' },
    { key: 'EnableHwEncoding', label: t('admin.playback.trickHwEncoding'), hint: t('admin.playback.trickHwEncodingHelp'), kind: 'bool' },
    { key: 'EnableKeyFrameOnlyExtraction', label: t('admin.playback.keyFramesOnly'), hint: t('admin.playback.keyFramesOnlyHelp'), kind: 'bool' },
    {
        key: 'ScanBehavior',
        label: t('admin.playback.scanBehavior'), hint: t('admin.playback.scanBehaviorHelp'),
        kind: 'select',
        options: [['NonBlocking', t('admin.playback.nonBlocking')], ['Blocking', t('admin.playback.blocking')]],
    },
    {
        key: 'ProcessPriority',
        label: t('admin.playback.processPriority'), hint: t('admin.playback.processPriorityHelp'),
        kind: 'select',
        options: [['Idle', t('admin.playback.priorityIdle')], ['BelowNormal', t('admin.playback.priorityBelowNormal')], ['Normal', t('admin.playback.priorityNormal')], ['AboveNormal', t('admin.playback.priorityAboveNormal')], ['High', t('admin.playback.priorityHigh')]],
    },
    { key: 'Interval', label: t('admin.playback.interval'), kind: 'number' },
    { key: 'ProcessThreads', label: t('admin.playback.processThreads'), hint: t('admin.playback.processThreadsHelp'), kind: 'number' },
    { key: 'TileWidth', label: t('admin.playback.tileWidth'), kind: 'number' },
    { key: 'TileHeight', label: t('admin.playback.tileHeight'), kind: 'number' },
    { key: 'Qscale', label: t('admin.playback.qscale'), hint: t('admin.playback.qscaleHelp'), kind: 'number' },
    { key: 'JpegQuality', label: t('admin.playback.jpegQuality'), hint: t('admin.playback.jpegQualityHelp'), kind: 'number' },
    { key: 'WidthResolutions', label: t('admin.playback.widths'), hint: t('admin.playback.widthsHelp'), kind: 'nums' },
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
