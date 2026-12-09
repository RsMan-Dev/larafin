import { For, createSignal, onCleanup } from 'solid-js';
import type { Channel, Item } from '../../../api/types.gen';
import { isItem } from '../../../lib/items';
import { t } from '../../../lib/i18n';

type Row = [string, string];
type Section = { title: string; rows: Row[] };

const rate = (bps?: number | null) => (bps ? (bps >= 1e6 ? t('player.units.mbps', { value: (bps / 1e6).toFixed(1) }) : t('player.units.kbps', { value: Math.round(bps / 1e3) })) : undefined);
const size = (bytes?: number | null) => (bytes ? (bytes >= 1e9 ? t('player.units.gb', { value: (bytes / 1e9).toFixed(2) }) : t('player.units.mb', { value: Math.round(bytes / 1e6) })) : undefined);
// Keeps only the fields the item defines, as jellyfin-web does.
const shown = (rows: [string, unknown][]) =>
    rows.filter(([, v]) => v !== undefined && v !== null && v !== '').map(([k, v]) => [k, String(v)] as Row);

export default function Stats(props: { video: HTMLVideoElement; item: Item | Channel | null; url: string; onClose: () => void }) {
    const [tick, setTick] = createSignal(0);
    const timer = setInterval(() => setTick((n) => n + 1), 1000);
    onCleanup(() => clearInterval(timer));

    const ahead = () => {
        const { buffered, currentTime } = props.video;
        let seconds = 0;
        for (let i = 0; i < buffered.length; i++) {
            if (buffered.start(i) <= currentTime && currentTime <= buffered.end(i)) seconds = buffered.end(i) - currentTime;
        }
        return seconds;
    };

    const sections = (): Section[] => {
        tick();
        const { video, item } = props;
        const query = new URLSearchParams(props.url.split('?')[1] ?? '');
        const transcoding = props.url.includes('.m3u8');
        const quality = video.getVideoPlaybackQuality?.();
        const streams = item?.MediaStreams ?? [];
        // The server puts size and bitrate on the media source, not on the item.
        const first = item?.MediaSources?.[0];
        const source = first && 'ETag' in first ? first : undefined;
        const v = streams.find((s) => s.Type === 'Video');
        const wantedAudio = query.get('AudioStreamIndex');
        const a =
            streams.find((s) => s.Type === 'Audio' && (wantedAudio !== null ? String(s.Index) === wantedAudio : s.IsDefault)) ??
            streams.find((s) => s.Type === 'Audio');
        const fps = v?.RealFrameRate ?? v?.AverageFrameRate;
        const cap = query.get('VideoBitRate');
        const reasons = [
            (cap || query.get('MaxWidth')) && t('player.stats.reasonBitrate'),
            (wantedAudio || query.get('SubtitleStreamIndex')) && t('player.stats.reasonBurn'),
        ].filter(Boolean);

        const play: Row[] = shown([
            [t('player.stats.method'), transcoding ? t('player.stats.transcoding') : t('player.stats.direct')],
            [t('player.stats.player'), t('player.stats.browser')],
            [t('player.stats.resolutionPlayed'), `${video.videoWidth} x ${video.videoHeight}`],
            [t('player.stats.droppedFrames'), quality?.droppedVideoFrames],
            [t('player.stats.buffer'), t('player.units.seconds', { value: ahead().toFixed(1) })],
            [t('player.stats.speed'), `${video.playbackRate}×`],
        ]);
        const origin: Row[] = shown([
            [t('player.stats.container'), item && isItem(item) ? item.Container : undefined],
            [t('player.stats.size'), size(source?.Size)],
            [t('player.stats.totalBitrate'), rate(source?.Bitrate)],
            [t('player.stats.videoCodec'), v?.Codec],
            [t('player.stats.videoProfile'), v?.Profile],
            [t('player.stats.resolution'), v?.Width ? `${v.Width} x ${v.Height}` : undefined],
            [t('player.stats.videoBitrate'), rate(v?.BitRate)],
            [t('player.stats.videoRange'), v?.VideoRangeType],
            [t('player.stats.fps'), fps ? Math.round(fps * 100) / 100 : undefined],
            [t('player.stats.audioCodec'), a?.Codec],
            [t('player.stats.channels'), a?.Channels],
            [t('player.stats.sampleRate'), a?.SampleRate ? t('player.units.khz', { value: a.SampleRate / 1000 }) : undefined],
            [t('player.stats.audioBitrate'), rate(a?.BitRate)],
        ]);
        const sections: Section[] = [
            { title: t('player.stats.playback'), rows: play },
            { title: t('player.stats.origin'), rows: origin },
        ];
        if (transcoding)
            sections.push({
                title: t('player.stats.transcoding'),
                rows: shown([
                    [t('player.stats.bitrateCap'), rate(Number(cap))],
                    [t('player.stats.maxWidth'), query.get('MaxWidth') && t('player.units.px', { value: String(query.get('MaxWidth')) })],
                    [t('player.stats.reason'), reasons.join(', ')],
                ]),
            });
        return sections;
    };

    return (
        <div class="popover absolute left-4 top-20 max-h-[70vh] max-w-[calc(100vw-2rem)] overflow-y-auto">
            {/* Side by side: a remote cannot scroll a panel, so it fits a TV screen whole. */}
            <div class="flex items-start">
            <For each={sections()}>
                {(s) => (
                    <section class="w-[22rem]">
                        <h3 class="label px-4 pt-4">{s.title}</h3>
                        <dl>
                            <For each={s.rows}>
                                {([k, v]) => (
                                    <div class="flex justify-between space-x-4 px-3 py-1">
                                        <dt class="text-soft">{k}</dt>
                                        <dd>{v}</dd>
                                    </div>
                                )}
                            </For>
                        </dl>
                    </section>
                )}
            </For>
            </div>
            <button type="button" data-nav aria-label={t('common.close')} class="bare focusable mt-2 h-12 w-full rounded px-3 hover:bg-white/10" onClick={() => props.onClose()}>
                {t('common.close')}
            </button>
        </div>
    );
}
