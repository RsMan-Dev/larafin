import { createSignal } from 'solid-js';
import type { Item } from '../api/types.gen';
import { maxBitrate, maxWidth } from './prefs';
import { kindOf } from './subtitles';

export type Stream = NonNullable<Item['MediaStreams']>[number];

type StreamOptions = {
    video: () => HTMLVideoElement;
    itemId: string;
    direct: string;
    tracks: (type: string) => Stream[];
    forceBurn: () => boolean;
    fail: (e: unknown) => void;
};

export function createStream(opts: StreamOptions) {
    const [audio, setAudio] = createSignal<number | null>(null);
    const [subtitle, setSubtitle] = createSignal(-1);
    const chosenSubtitle = () => opts.tracks('Subtitle').find((s) => s.Index === subtitle());
    // The direct stream plays the file's default audio and no subtitle: another audio track or a burned-in subtitle needs HLS.
    const source = () => {
        const audios = opts.tracks('Audio');
        const fileAudio = (audios.find((s) => s.IsDefault) ?? audios[0])?.Index;
        const chosen = chosenSubtitle();
        const burn = chosen && (opts.forceBurn() || kindOf(chosen) === 'burn');
        // A bitrate or size cap below the file's own needs the transcode.
        const vtrack = opts.tracks('Video')[0] as { BitRate?: number; Width?: number } | undefined;
        const capped =
            (maxBitrate() > 0 && (vtrack?.BitRate ?? 0) > maxBitrate()) || (maxWidth() > 0 && (vtrack?.Width ?? 0) > maxWidth());
        const transcoded = opts.direct.includes('.m3u8');
        if (!transcoded && !burn && !capped && (audio() === null || audio() === fileAudio)) return opts.direct;
        const query = new URLSearchParams();
        if (capped && maxBitrate()) query.set('VideoBitRate', String(maxBitrate()));
        // No wider than the screen: a software 4K encode runs slower than playback.
        const width = Math.min(maxWidth() > 0 ? maxWidth() : Infinity, Math.round(screen.width * (window.devicePixelRatio || 1)));
        if ((vtrack?.Width ?? 0) > width) query.set('MaxWidth', String(width));
        if (audio() !== null) query.set('AudioStreamIndex', String(audio()));
        if (burn) query.set('SubtitleStreamIndex', String(subtitle()));
        // A text track is sent apart unless asked drawn: the fallback when the page cannot render it.
        if (burn) query.set('SubtitleMethod', 'Encode');
        return `/web/items/${opts.itemId}/hls/main.m3u8?${query}`;
    };

    let hls: { destroy(): void } | undefined;
    const load = (url: string) => {
        hls?.destroy();
        hls = undefined;
        const video = opts.video();
        if (!url.includes('.m3u8')) {
            video.src = url;
            return;
        }
        // As Jellyfin, hls.js wherever MSE exists: the native HLS of Android WebViews seeks and switches badly.
        void import('hls.js').then(({ default: Hls }) => {
            if (!Hls.isSupported()) {
                video.src = url;
                return;
            }
            // Segments are encoded on request: the first byte may come later than hls.js's 10 s default.
            const frag = Hls.DefaultConfig.fragLoadPolicy.default;
            const player = new Hls({ fragLoadPolicy: { default: { ...frag, maxTimeToFirstByteMs: 30000 } } });
            player.on(Hls.Events.ERROR, (_, data) => data.fatal && opts.fail(data.details));
            player.loadSource(url);
            player.attachMedia(video);
            hls = player;
        }, opts.fail);
    };
    const destroy = () => hls?.destroy();

    return { audio, setAudio, subtitle, setSubtitle, source, load, destroy };
}
