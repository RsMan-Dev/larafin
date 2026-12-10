import { createSignal } from 'solid-js';
import type Hls from 'hls.js';
import type { Item } from '../api/types.gen';
import { Playback_stopEncoding } from '../api/apis/Playback';
import { bandwidth } from './bitrate';
import { maxBitrate, maxWidth } from './prefs';
import { kindOf } from './subtitles';
import { keyed, tokenHeader } from '../lib/framed';

export type Stream = NonNullable<Item['MediaStreams']>[number];

type StreamOptions = {
    video: () => HTMLVideoElement;
    itemId: string;
    direct: string;
    // The source's container, for the files a TV plays untouched that a browser does not.
    container: () => string | null | undefined;
    tracks: (type: string) => Stream[];
    forceBurn: () => boolean;
    fail: (e: unknown) => void;
    // Told before a direct play falls back to HLS, so the page keeps the position reached.
    fallback?: () => void;
};

// What this screen plays untouched, asked of MSE as jellyfin-web's browserDeviceProfile does: HEVC Main 10, AV1 Main
// 8 and 10-bit, H.264 High 10, HDR when the display shows it (webOS TVs all do, whatever their Chromium reports).
// A source that fits is copied, never encoded down to SDR.
const mse = (codecs: string) => !!window.MediaSource?.isTypeSupported(`video/mp4; codecs="${codecs}"`);
const webOs = /web0s|webos/i.test(navigator.userAgent);
const hevc = mse('hvc1.2.4.L153.B0') || mse('hev1.2.4.L153.B0');
const av1 = mse('av01.0.15M.08') && mse('av01.0.15M.10');
const high10 = mse('avc1.6e0033') && !webOs;
const hdr = matchMedia('(dynamic-range: high)').matches || webOs;
const ranges = hdr ? 'SDR,HDR10,HDR10Plus,HLG' : 'SDR';
const fits = (v: Stream | undefined, codec: string) => v?.Codec === codec && (hdr || v?.VideoRange !== 'HDR');
// As jellyfin-web's canPlayMkv and webOS profile: the TV's own player opens MKV and MP4 with these audio codecs, the file sent as stored.
const tvAudio = ['aac', 'mp3', 'ac3', 'eac3', 'flac', 'opus'];
const copyable = (v?: Stream) => (v?.Codec === 'h264' && (high10 || v.BitDepth !== 10)) || (hevc && fits(v, 'hevc')) || (av1 && fits(v, 'av1'));
// The codec limits as URL options: an interlaced or High 10 H.264 source is encoded, not copied to a screen that fails it.
const limits: [string, string][] = [
    ['VideoCodec', ['h264', hevc && 'hevc', av1 && 'av1'].filter(Boolean).join(',')],
    ['h264-profile', `high,main,baseline,constrainedbaseline${high10 ? ',high10' : ''}`],
    // webOS TVs deinterlace in hardware, as jellyfin-web counts on.
    ...(webOs ? [] : [['h264-deinterlace', 'true'], ['hevc-deinterlace', 'true']] as [string, string][]),
    ...(hevc ? [['hevc-rangetype', ranges], ['hevc-profile', 'main,main10']] as [string, string][] : []),
    ...(av1 ? [['av1-rangetype', ranges], ['av1-profile', 'main']] as [string, string][] : []),
    // AV1 and HEVC are carried in fragmented MP4 only.
    ...(hevc || av1 ? [['SegmentContainer', 'mp4']] as [string, string][] : []),
];

const newId = () => Math.random().toString(16).slice(2);
const stopEncoding = (id?: string) => {
    if (id) void Playback_stopEncoding({ query: { playSessionId: id } }).catch(() => undefined);
};

export function createStream(opts: StreamOptions) {
    const [audio, setAudio] = createSignal<number | null>(null);
    const [subtitle, setSubtitle] = createSignal(-1);
    const [playSession, setPlaySession] = createSignal<string | undefined>();
    const [forceHls, setForceHls] = createSignal(false);
    const chosenSubtitle = () => opts.tracks('Subtitle').find((s) => s.Index === subtitle());
    // The lower of the user's cap and the measured bandwidth (Infinity when neither is known).
    const limit = () => Math.min(maxBitrate() > 0 ? maxBitrate() : Infinity, bandwidth() ?? Infinity);
    // The direct stream plays the file's default audio and no subtitle: another audio track or a burned-in subtitle needs HLS.
    const source = () => {
        const audios = opts.tracks('Audio');
        const fileAudio = (audios.find((s) => s.IsDefault) ?? audios[0])?.Index;
        const chosen = chosenSubtitle();
        const burn = chosen && (opts.forceBurn() || kindOf(chosen) === 'burn');
        // A bitrate or size cap below the file's own needs the transcode.
        const vtrack = opts.tracks('Video')[0];
        const capped = (vtrack?.BitRate ?? 0) > limit() || (maxWidth() > 0 && (vtrack?.Width ?? 0) > maxWidth());
        const tvDirect = webOs && copyable(vtrack) && ['mkv', 'mp4', 'm4v'].includes(opts.container() ?? '') && tvAudio.includes(audios.find((s) => s.Index === fileAudio)?.Codec ?? '');
        const direct = tvDirect ? `/web/items/${opts.itemId}/stream` : opts.direct;
        const transcoded = direct.includes('.m3u8');
        if (!transcoded && !burn && !capped && !forceHls() && (audio() === null || audio() === fileAudio)) return direct;
        const query = new URLSearchParams();
        if (Number.isFinite(limit())) query.set('VideoBitRate', String(limit()));
        // No wider than the screen: a software 4K encode runs slower than playback.
        // A copied source keeps its size: the TV's page is 1080p, its panel 4K.
        // Tone mapping HDR in software takes 27 s per 20 s at 3440 wide and 19 s at 1920 (measured on the server): 1080p at most.
        const screenWidth = copyable(vtrack) ? Infinity : Math.min(vtrack?.VideoRange === 'HDR' ? 1920 : Infinity, Math.round(screen.width * (window.devicePixelRatio || 1)));
        const width = Math.min(maxWidth() > 0 ? maxWidth() : Infinity, screenWidth);
        if ((vtrack?.Width ?? 0) > width) query.set('MaxWidth', String(width));
        if (audio() !== null) query.set('AudioStreamIndex', String(audio()));
        for (const [k, v] of limits) query.set(k, v);
        if (burn) query.set('SubtitleStreamIndex', String(subtitle()));
        // A text track is sent apart unless asked drawn: the fallback when the page cannot render it.
        if (burn) query.set('SubtitleMethod', 'Encode');
        return `/web/items/${opts.itemId}/hls/main.m3u8?${query}`;
    };

    let hls: Hls | undefined;
    let offs: (() => void)[] = [];
    let stopTimer: ReturnType<typeof setTimeout> | undefined;
    let gen = 0;
    let recovered = 0;
    let swapped = 0;
    const on = (el: HTMLVideoElement, type: string, fn: () => void, o?: AddEventListenerOptions) => {
        el.addEventListener(type, fn, o);
        offs.push(() => el.removeEventListener(type, fn, o));
    };
    const teardown = () => {
        gen++;
        clearTimeout(stopTimer);
        offs.forEach((off) => off());
        offs = [];
        hls?.destroy();
        hls = undefined;
        recovered = swapped = 0;
    };
    const destroy = () => {
        stopEncoding(playSession());
        teardown();
    };
    const giveUp = (reason: string) => {
        destroy();
        opts.fail(reason);
    };
    // jellyfin-web's handleHlsJsMediaError: a plain recovery at most every 3 s, else one with the audio codec swapped, else give up.
    const recoverMedia = (reason: string) => {
        if (!hls) return;
        const now = Date.now();
        if (now - recovered > 3000) {
            recovered = now;
            hls.recoverMediaError();
        } else if (now - swapped > 3000) {
            swapped = now;
            hls.swapAudioCodec();
            hls.recoverMediaError();
        } else giveUp(reason);
    };
    const load = (url: string, start?: number) => {
        const previous = playSession();
        stopEncoding(previous);
        teardown();
        const video = opts.video();
        const hlsUrl = url.includes('.m3u8');
        const id = hlsUrl ? newId() : undefined;
        setPlaySession(id);
        const src = id ? `${url}${url.includes('?') ? '&' : '?'}PlaySessionId=${id}` : url;
        const reason = (err: MediaError) => err.message || `media error ${err.code}`;
        // Direct play failed: the same item is asked as HLS, from the position reached.
        const fallback = (e: string) => {
            if (hlsUrl) return opts.fail(e);
            opts.fallback?.();
            setForceHls(true);
            load(source(), video.currentTime);
        };
        on(video, 'error', () => {
            const err = video.error;
            if (!err || err.code === 1) return;
            if (err.code === 2) return hls ? hls.startLoad() : fallback(reason(err));
            if (err.code === 3) return hls ? recoverMedia(reason(err)) : fallback(reason(err));
            return hls ? giveUp(reason(err)) : fallback(reason(err));
        });
        if (!hlsUrl) {
            setPlaySession(undefined);
            video.src = keyed(src);
            if (start !== undefined) on(video, 'loadedmetadata', () => (video.currentTime = start), { once: true });
            return;
        }
        // As Jellyfin, hls.js wherever MSE exists: the native HLS of Android WebViews seeks and switches badly.
        const mine = gen;
        void import('hls.js').then(({ default: Hls }) => {
            if (mine !== gen) return;
            if (!Hls.isSupported()) {
                // shortcut: native HLS fetches its segments without the token, so a cross-site HTTP frame without MSE cannot play.
                video.src = keyed(src);
                return;
            }
            // Segments are encoded on request: the first byte may come later than hls.js's 10 s default.
            const frag = Hls.DefaultConfig.fragLoadPolicy.default;
            // Small buffers at high bitrates on the browsers that keep them in memory; as Jellyfin's browser.js, a TV's WebView is no Chrome.
            const buffer = limit() >= 25000000 && /Chrome|Edg|Firefox/.test(navigator.userAgent) && !/Web0S|Tizen/.test(navigator.userAgent) ? 6 : 30;
            const player = new Hls({
                xhrSetup: (xhr) => Object.entries(tokenHeader()).forEach(([k, v]) => xhr.setRequestHeader(k, v)),
                fragLoadPolicy: { default: { ...frag, maxTimeToFirstByteMs: 30000 } },
                manifestLoadingTimeOut: 20000,
                backBufferLength: Infinity,
                // A seek decodes from its fragment's key frame, seconds of frames on a slow decoder: hls.js's 2 s nudge restarted it there, forever.
                highBufferWatchdogPeriod: 10,
                lowLatencyMode: false,
                startPosition: start ?? -1,
                maxBufferLength: buffer,
                maxMaxBufferLength: buffer,
            });
            player.on(Hls.Events.ERROR, (_, data) => {
                if (!data.fatal) return;
                if (data.type === Hls.ErrorTypes.NETWORK_ERROR) return (data.response?.code ?? 0) >= 400 ? giveUp(data.details) : player.startLoad();
                if (data.type === Hls.ErrorTypes.MEDIA_ERROR) return recoverMedia(data.details);
                opts.fail(data.details);
            });
            player.loadSource(src);
            player.attachMedia(video);
            hls = player;
            // The encode of the previous session may still run after the switch: stopped again.
            stopTimer = setTimeout(() => stopEncoding(previous), 1000);
        }, opts.fail);
    };

    /** Where a seek to `sec` shows at once: the start of its HLS fragment, which opens on a key frame. A seek forward of `from` never lands behind it. */
    const keyframe = (sec: number, from: number) => {
        const frag = hls?.latestLevelDetails?.fragments.find((f) => sec >= f.start && sec < f.end);
        if (!frag) return sec;
        // A tenth past the start: the playlist's times are rounded to the millisecond, and a key frame a hair later sends the seek back a whole fragment.
        return (sec > from && frag.start <= from ? frag.end : frag.start) + 0.1;
    };

    return { audio, setAudio, subtitle, setSubtitle, source, load, destroy, playSession, keyframe };
}
