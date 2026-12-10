// jellyfin-web's browser.js and the feature probes of its browserDeviceProfile.js.
// jellyfin-web's browserDeviceProfile.js, so the server decides for this screen as it does for Jellyfin's own web client.
export const ua = navigator.userAgent;
export const version = (re: RegExp) => Number(re.exec(ua)?.[1] ?? 0);
export const tizenVersion = ua.includes('Tizen') ? (version(/Tizen (\d+(?:\.\d+)?)/) || 4) : 0;
export const web0sVersion = /Web0S|webOS/i.test(ua) ? webOsVersion() : 0;
export const tizen = tizenVersion > 0;
export const web0s = web0sVersion > 0;
export const ios = /iPad|iPhone|iPod/.test(ua) || (navigator.platform === 'MacIntel' && navigator.maxTouchPoints > 1);
export const ps4 = /PlayStation 4/.test(ua);
// The iOS of a Safari that hides it as a Mac (iPadOS 13+) is at least 13.
export const iosVersion = ios ? version(/OS (\d+)[_.]\d/) || 13 : 0;
export const edge = /Edg\//.test(ua);
export const firefox = /Firefox\//.test(ua);
export const safari = /Safari\//.test(ua) && !/Chrome\/|Chromium\/|Edg\/|Android/.test(ua) && !tizen && !web0s;
export const chrome = /Chrome\//.test(ua) && !edge && !tizen && !web0s;
export const android = /Android/.test(ua);
export const mobile = android || ios || /Mobile/.test(ua);
export const major = version(/(?:Chrome|Firefox|Version)\/(\d+)/);

// The Chromium under webOS tells the TV's generation (webOS 3.5 from 53, 4 from 68, 5 from 79, 6 from 87, 22 from 94, 23 from 108, 24 from 120, 25 from 126).
function webOsVersion() {
    const chromium = version(/Chrome\/(\d+)/);
    const table: [number, number][] = [[126, 25], [120, 24], [108, 23], [94, 22], [87, 6], [79, 5], [68, 4], [53, 3.5]];
    return table.find(([c]) => chromium >= c)?.[1] ?? 3;
}

export const video = document.createElement('video');
export const audioEl = document.createElement('audio');
export const can = (type: string, el: HTMLMediaElement = video) => !!el.canPlayType?.(type).replace(/no/, '');
export const audioFormat = (format: string) => {
    if (format === 'flac' || format === 'asf') {
        if (tizen || web0s) return true;
    } else if (format === 'wma') {
        if (tizen) return true;
    } else if (format === 'opus') {
        if (web0s) return web0sVersion >= 3.5;
    } else if (format === 'alac') {
        if (ios || (safari && /Macintosh/.test(ua))) return true;
    } else if (format === 'mp2') return false;
    const type = format === 'webma' ? 'audio/webm' : format === 'opus' ? 'audio/ogg; codecs="opus"' : `audio/${format}`;
    return can(type, audioEl);
};

export const h264 = can('video/mp4; codecs="avc1.42E01E, mp4a.40.2"');
export const hevcLevel = (s: string) => can(`video/mp4; codecs="hvc1.${s}"`) || can(`video/mp4; codecs="hev1.${s}"`);
export const hevc = tizen || web0s || ['1.L120', '1.0.L120'].some(hevcLevel);
export const av1 = tizenVersion >= 5.5 || web0sVersion >= 5 || (can('video/mp4; codecs="av01.0.15M.08"') && can('video/mp4; codecs="av01.0.15M.10"'));
export const av1Level = (n: number) => can(`video/mp4; codecs="av01.0.${n}M.08"`) && can(`video/mp4; codecs="av01.0.${n}M.10"`);
export const vp8 = can('video/webm; codecs="vp8"');
export const vp9 = can('video/webm; codecs="vp9"');
export const ac3 = tizen || web0s || can('audio/mp4; codecs="ac-3"');
export const eac3 = tizen || web0s || can('audio/mp4; codecs="ec-3"');
export const ac3Hls = tizen || web0s || can('application/x-mpegurl; codecs="avc1.42E01E, ac-3"') || can('application/vnd.apple.mpegURL; codecs="avc1.42E01E, ac-3"');
export const mp3Hls = can('application/x-mpegurl; codecs="avc1.64001E, mp4a.40.34"') || can('application/vnd.apple.mpegURL; codecs="avc1.64001E, mp4a.40.34"');
export const mp3 = can('video/mp4; codecs="avc1.640029, mp4a.69"') || can('video/mp4; codecs="avc1.640029, mp4a.6B"') || can('video/mp4; codecs="avc1.640029, mp3"');
export const nativeHls = tizen || can('application/x-mpegURL') || can('application/vnd.apple.mpegURL');
export const hls = nativeHls || window.MediaSource != null;
export const mkv = !(firefox && major < 160) && (tizen || web0s || can('video/x-matroska') || can('video/mkv') || (edge && /Windows/.test(ua)));
export const speakers = (() => {
    try {
        return new AudioContext().destination.maxChannelCount;
    } catch {
        return -1;
    }
})();
export const surround = safari || chrome || edge || firefox || tizen || web0s;
export const channels = (ac3 || eac3) && surround ? Math.max(speakers, 6) : speakers > 2 ? (surround ? speakers : 2) : speakers > 0 ? speakers : surround ? 6 : 2;

export const hdr10 = tizen || web0s || (safari && (ios || /Macintosh/.test(ua))) || (edge && major >= 121) || (chrome && !mobile) || (firefox && /Macintosh/.test(ua) && major >= 100);
export const doVi = safari && (ios || /Macintosh/.test(ua));
export const mpeg2 = tizen || web0s;
export const vc1 = tizen || web0s || can('video/mp4; codecs="vc-1"');


// jellyfin-web's htmlMediaHelper.enableHlsJsPlayer(ForCodecs): hls.js, or the element's own HLS (iOS, TVs, simple playback of a known length).
export const enableHlsJsPlayer = (runTimeTicks: number | null | undefined, vp9Source: boolean) => {
    if (!ios && safari && vp9Source) return true;
    if (window.MediaSource == null || ios || tizen || web0s) return false;
    if (can('application/x-mpegURL') || can('application/vnd.apple.mpegURL')) {
        if (android || chrome || edge || /OPR\//.test(ua)) return true;
        if (runTimeTicks) return false;
    }
    return true;
};
