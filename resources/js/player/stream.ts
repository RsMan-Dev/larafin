import { createSignal } from 'solid-js';
import type Hls from 'hls.js';
import type { Item, PlaybackInfoBody } from '../api/types.gen';
import { Playback_stopEncoding } from '../api/apis/Playback';
import { LiveTv_playbackInfoPost } from '../api/apis/LiveTv';
import { deviceProfile } from './profile';
import { bandwidth } from './bitrate';
import { maxBitrate, playbackSettings } from './prefs';
import { localPref } from '../lib/prefs';
import { keyed, tokenHeader } from '../lib/framed';
import { enableHlsJsPlayer } from './browser';

export type Stream = NonNullable<Item['MediaStreams']>[number];

type StreamOptions = {
    video: () => HTMLVideoElement;
    itemId: string;
    forceBurn: () => boolean;
    runTimeTicks?: () => number | null | undefined;
    vp9Source?: () => boolean;
    fail: (e: unknown) => void;
    // Told before a direct play falls back to HLS, so the page keeps the position reached.
    fallback?: () => void;
};

const newId = () => Math.random().toString(16).slice(2);
const stopEncoding = (id?: string) => {
    if (id) void Playback_stopEncoding({ query: { playSessionId: id } }).catch(() => undefined);
};

export function createStream(opts: StreamOptions) {
    const [audio, setAudio] = createSignal<number | null>(null);
    const [subtitle, setSubtitle] = createSignal(-1);
    const [playSession, setPlaySession] = createSignal<string | undefined>();
    const [forceHls, setForceHls] = createSignal(false);
    // The server burns the chosen subtitle into the video: the page must not draw it as well.
    const [burned, setBurned] = createSignal(false);
    // The lower of the user's cap and the measured bandwidth (Infinity when neither is known).
    const limit = () => Math.min(maxBitrate() > 0 ? maxBitrate() : Infinity, bandwidth() ?? Infinity);
    // What shapes the decision: a change of it asks the server again.
    const key = () => [audio(), subtitle(), limit(), opts.forceBurn(), forceHls()].join('/');
    const [url, setUrl] = createSignal('');
    let asked = 0;
    // As jellyfin-web: the device profile goes to PlaybackInfo, and the answer (direct play, or the transcoding URL) is followed.
    const decide = async (): Promise<string> => {
        const profile = deviceProfile(await playbackSettings(opts.runTimeTicks?.()));
        // A text track the page cannot draw is asked burned in: no external subtitle format is offered.
        if (opts.forceBurn()) profile.SubtitleProfiles = [];
        const body: PlaybackInfoBody = {
            DeviceProfile: profile,
            MediaSourceId: opts.itemId,
            MaxStreamingBitrate: Number.isFinite(limit()) ? limit() : undefined,
            AudioStreamIndex: audio(),
            SubtitleStreamIndex: subtitle(),
            EnableDirectPlay: !forceHls(),
            EnableDirectStream: !forceHls(),
            EnableTranscoding: true,
            AlwaysBurnInSubtitleWhenTranscoding: localPref('alwaysBurnInSubtitleWhenTranscoding') === 'true',
        };
        const data = await LiveTv_playbackInfoPost({ path: { itemId: opts.itemId }, body });
        const same = (id: string) => id.replace(/-/g, '') === opts.itemId.replace(/-/g, '');
        const chosen = data?.MediaSources.find((m) => same(m.Id)) ?? data?.MediaSources[0];
        if (!chosen) throw new Error('no playable source');
        setBurned(chosen.MediaStreams?.find((m) => m.Type === 'Subtitle' && m.Index === subtitle())?.DeliveryMethod === 'Encode');
        if (chosen.SupportsDirectPlay || chosen.SupportsDirectStream) return `/web/items/${opts.itemId}/stream`;
        if (chosen.TranscodingUrl) return chosen.TranscodingUrl;
        throw new Error('no playable stream');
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
        // The transcoding URL carries the session PlaybackInfo opened.
        const id = hlsUrl ? (/[?&]PlaySessionId=([^&]+)/.exec(url)?.[1] ?? newId()) : undefined;
        setPlaySession(id);
        const src = id && !url.includes('PlaySessionId=') ? `${url}${url.includes('?') ? '&' : '?'}PlaySessionId=${id}` : url;
        const reason = (err: MediaError) => err.message || `media error ${err.code}`;
        // Direct play failed: the same item is asked as HLS, from the position reached.
        const fallback = (e: string) => {
            if (hlsUrl) return opts.fail(e);
            opts.fallback?.();
            setForceHls(true);
            void reload(video.currentTime);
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
        // As Jellyfin: the element's own HLS where enableHlsJsPlayer says so. It fetches without our header: the URL carries ApiKey.
        const native = () => {
            video.src = keyed(src);
            if (start !== undefined) on(video, 'loadedmetadata', () => (video.currentTime = start), { once: true });
        };
        if (!enableHlsJsPlayer(opts.runTimeTicks?.(), opts.vp9Source?.() ?? false)) return native();
        const mine = gen;
        void import('hls.js').then(({ default: Hls }) => {
            if (mine !== gen) return;
            if (!Hls.isSupported()) return native();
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

    /** Asks the server how to play with the current choices, then loads the answer from `start`. */
    const reload = async (start?: number) => {
        const mine = ++asked;
        try {
            const next = await decide();
            if (mine !== asked) return;
            setUrl(next);
            load(next, start);
        } catch (e) {
            if (mine === asked) opts.fail(e);
        }
    };

    return { audio, setAudio, subtitle, setSubtitle, key, url, reload, load, destroy, playSession, keyframe, burned };
}
