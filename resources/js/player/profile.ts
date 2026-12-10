import type { CodecProfile, SubtitleProfile, DeviceProfile, DirectPlayProfile, ProfileCondition, TranscodingProfile } from '../api/types.gen';
import * as b from './browser';

// jellyfin-web's browserDeviceProfile.js: the server decides for this screen as it does for Jellyfin's own web client.
const cond = (Property: string, Condition: string, Value: string, IsRequired = false): ProfileCondition => ({ Condition, Property, Value, IsRequired });
const { tizen, web0s, safari, edge, firefox, chrome, mobile, ios, android } = b;
const macOs = /Macintosh/.test(b.ua);

/** The user settings jellyfin-web's profile reads (its app and user settings). */
export type Settings = {
    dts: boolean; trueHd: boolean; channels: number; pgs: boolean; burnIn: string; limitSegment: boolean;
    remuxFlac: boolean; remuxMp3: boolean; noVbr: boolean; hi10p: boolean; fmp4: boolean;
    width: number; limitRes: boolean; preferVideo: string; preferAudio: string; runTicks?: number | null;
};

// jellyfin-web's enableHlsJsPlayer: where hls.js carries the stream, its MSE cannot take some audio codecs in HLS.
function hlsJs(ticks?: number | null) {
    if (window.MediaSource == null || ios || tizen || web0s) return false;
    if (b.nativeHls) return android || chrome || edge || !ticks;
    return true;
}


function audioCodecs(s: Settings) {
    const direct: string[] = [];
    const mkv: string[] = [];
    const ts: string[] = [];
    const fmp4: string[] = [];
    const all = (list: string[], ...codecs: string[]) => list.push(...codecs);
    if (b.can('video/mp4; codecs="avc1.640029, mp4a.40.2"')) [direct, mkv, ts, fmp4].forEach((l) => l.push('aac'));
    if (b.mp3) all(direct, 'mp3'), all(mkv, 'mp3');
    if (safari || b.mp3) ts.push('mp3');
    if (b.mp3Hls) fmp4.push('mp3');
    if (b.ac3) {
        all(direct, 'ac3'), all(mkv, 'ac3'), edge && fmp4.push('ac3');
        if (b.eac3) all(direct, 'eac3'), all(mkv, 'eac3'), edge && fmp4.push('eac3');
        if (b.ac3Hls) all(ts, 'ac3'), all(fmp4, 'ac3'), b.eac3 && (all(ts, 'eac3'), all(fmp4, 'eac3'));
    }
    const mp2 = !android && (tizen || web0s || (b.mp3 && (chrome || edge || firefox)));
    if (mp2) all(direct, 'mp2'), all(ts, 'mp2'), all(fmp4, 'mp2'), tizen && mkv.push('mp2');
    // DTS is played where the engine says so, and not by the TV generations that dropped it.
    const noDts = b.tizenVersion >= 4 || (b.web0sVersion >= 5 && b.web0sVersion < 23);
    if (s.dts || (!noDts && (b.can('video/mp4; codecs="dts-"') || b.can('video/mp4; codecs="dts+"')))) all(direct, 'dca', 'dts'), all(mkv, 'dca', 'dts');
    if (tizen || web0s) all(direct, 'pcm_s16le', 'pcm_s24le'), all(mkv, 'pcm_s16le', 'pcm_s24le');
    if (s.trueHd) all(direct, 'truehd'), all(mkv, 'truehd');
    if (tizen) all(direct, 'aac_latm'), all(mkv, 'aac_latm');
    const webm = ['vorbis'];
    if (b.audioFormat('opus')) {
        if (!tizen) direct.push('opus');
        all(mkv, 'opus'), webm.push('opus'), fmp4.push('opus');
    }
    if (b.audioFormat('flac') && !tizen) all(direct, 'flac'), all(mkv, 'flac'), all(fmp4, 'flac');
    if (b.audioFormat('alac')) all(direct, 'alac'), all(mkv, 'alac'), all(fmp4, 'alac');
    if ((!safari && b.vp8) || tizen) all(direct, 'vorbis'), all(mkv, 'vorbis');
    const off = hlsJs(s.runTicks) ? [...(edge ? [] : ['ac3', 'eac3']), ...(chrome || edge || firefox ? [] : ['opus'])] : [];
    for (const l of [ts, fmp4]) l.splice(0, l.length, ...l.filter((c) => !off.includes(c)));
    return { direct, mkv, ts, fmp4, webm };
}

function videoCodecs() {
    const mp4: string[] = [];
    const webm: string[] = [];
    const ts: string[] = [];
    const fmp4: string[] = [];
    if (b.av1 && (safari || tizen || web0s || (!mobile && (edge || firefox || chrome)))) fmp4.push('av1');
    if (b.hevc && (edge || safari || tizen || web0s || (chrome && (!android || b.major >= 105)) || (firefox && b.major >= 134))) fmp4.push('hevc');
    if (b.h264) mp4.push('h264'), ts.push('h264'), fmp4.push('h264');
    if (b.hevc) mp4.push('hevc'), (tizen || web0s) && ts.push('hevc');
    if (b.mpeg2) mp4.push('mpeg2video');
    if (b.vc1) mp4.push('vc1');
    if (tizen) mp4.push('msmpeg4v2');
    if (b.vp8) webm.push('vp8');
    const webmOk = !safari || (b.major >= 15 && b.major < 17);
    if (b.vp9) {
        if (!ios && !(firefox && macOs)) mp4.push('vp9');
        if (safari || edge || chrome || firefox) fmp4.push('vp9');
        if (webmOk) webm.push('vp9');
    }
    if (b.av1) mp4.push('av1'), webmOk && webm.push('av1');
    return { mp4, webm, ts, fmp4 };
}

// Containers no browser can be probed for, that some TVs play.
function containerProfile(container: string, audio: string[]): DirectPlayProfile | undefined {
    const tv = tizen || web0s;
    const h264 = ['h264'];
    const withHevc = tv && b.hevc ? ['h264', 'hevc'] : h264;
    const extra = [...(b.vc1 ? ['vc1'] : []), ...(b.mpeg2 ? ['mpeg2video'] : [])];
    const table: Record<string, [boolean, string[], string?]> = {
        asf: [tv, []], wmv: [tv, []], avi: [tv, b.tizenVersion >= 4 ? withHevc : []], mpg: [tv, []], mpeg: [tv, []],
        flv: [tizen, []], '3gp': [tizen, []], mts: [tizen, []], trp: [tizen, []], vob: [tizen, []], vro: [tizen, []],
        mov: [safari || tv || chrome || edge, h264], m2ts: [tv, [...h264, ...extra]], ts: [tv, [...withHevc, ...extra], 'ts,mpegts'],
    };
    const [ok, video, name] = table[container];
    const noAudio = container === 'asf' || container === 'wmv';
    return ok ? { Container: name ?? container, Type: 'Video', VideoCodec: video.join(','), AudioCodec: noAudio ? '' : audio.join(',') } : undefined;
}

const secondaryAudio = !!(b.video as { audioTracks?: unknown }).audioTracks && !firefox && (b.tizenVersion >= 5.5 && b.tizenVersion < 8 || !tizen) && (b.web0sVersion >= 4 || !web0s);

function directPlay(s: Settings, audio: ReturnType<typeof audioCodecs>, video: ReturnType<typeof videoCodecs>): DirectPlayProfile[] {
    const out: DirectPlayProfile[] = [];
    if (video.webm.length) out.push({ Container: 'webm', Type: 'Video', VideoCodec: video.webm.join(','), AudioCodec: audio.webm.join(',') });
    if (video.mp4.length) out.push({ Container: 'mp4,m4v', Type: 'Video', VideoCodec: video.mp4.join(','), AudioCodec: audio.direct.join(',') });
    if (b.mkv && video.mp4.length) out.push({ Container: 'mkv', Type: 'Video', VideoCodec: video.mp4.join(','), AudioCodec: audio.mkv.join(',') });
    for (const c of ['m2ts', 'wmv', 'ts', 'asf', 'avi', 'mpg', 'mpeg', 'flv', '3gp', 'mts', 'trp', 'vob', 'vro', 'mov']) {
        const p = containerProfile(c, audio.direct);
        if (p) out.push(p);
    }
    for (const f of ['opus', 'mp3', 'mp2', 'aac', 'flac', 'alac', 'webma', 'wma', 'wav', 'ogg', 'oga'].filter(b.audioFormat)) {
        if (f === 'mp3' && !b.mp3Hls) out.push({ Container: 'ts', AudioCodec: 'mp3', Type: 'Audio' });
        if (f === 'flac' && s.remuxFlac) out.push({ Container: 'mp4', AudioCodec: 'flac', Type: 'Audio' });
        else if (f !== 'mp3' || !s.remuxMp3) out.push({ Container: f, Type: 'Audio' });
        if (f === 'opus' || f === 'webma') out.push({ Container: 'webm', AudioCodec: f, Type: 'Audio' });
        if (f === 'aac' || f === 'alac') out.push({ Container: 'm4a', AudioCodec: f, Type: 'Audio' }, { Container: 'm4b', AudioCodec: f, Type: 'Audio' });
    }
    if (safari && b.major >= 17 && b.can('audio/x-caf; codecs="opus"', b.audioEl)) out.push({ Container: 'mp4', AudioCodec: 'opus', Type: 'Audio' });
    return out;
}

function transcoding(s: Settings, audio: ReturnType<typeof audioCodecs>, video: ReturnType<typeof videoCodecs>, direct: DirectPlayProfile[]): TranscodingProfile[] {
    const out: TranscodingProfile[] = [];
    const breakOnNonKeyFrames = ios || macOs || edge || !b.nativeHls;
    const channels = String(channels0(s));
    const minSegments = ios || macOs ? 2 : 1;
    // Where the TV's own HLS plays fMP4, or the engine's MSE does (hls.js).
    const fmp4 = s.fmp4 && !((safari || tizen || web0s) && !(b.tizenVersion >= 5 || b.web0sVersion >= 3.5 || ios || macOs)) && !(firefox && b.major === 149);
    if (b.hls) out.push({ Container: fmp4 ? 'mp4' : 'ts', Type: 'Audio', AudioCodec: 'aac', Context: 'Streaming', Protocol: 'hls', MaxAudioChannels: channels, MinSegments: String(minSegments), BreakOnNonKeyFrames: breakOnNonKeyFrames, EnableAudioVbrEncoding: !s.noVbr });
    for (const f of ['aac', 'mp3', 'opus', 'wav'].filter(b.audioFormat)) out.push({ Container: f, Type: 'Audio', AudioCodec: f, Context: 'Streaming', Protocol: 'http', MaxAudioChannels: channels });
    for (const f of ['opus', 'mp3', 'aac', 'wav'].filter(b.audioFormat)) out.push({ Container: f, Type: 'Audio', AudioCodec: f, Context: 'Static', Protocol: 'http', MaxAudioChannels: channels });
    if (!b.hls) return out;
    const hlsProfile = (Container: string, v: string[], a: string[]) => {
        direct.push({ Container: 'hls', Type: 'Video', VideoCodec: v.join(','), AudioCodec: a.join(',') });
        out.push({ Container, Type: 'Video', AudioCodec: a.join(','), VideoCodec: v.join(','), Context: 'Streaming', Protocol: 'hls', MaxAudioChannels: channels, MinSegments: String(minSegments), BreakOnNonKeyFrames: breakOnNonKeyFrames, SegmentLength: s.limitSegment ? 1 : undefined });
    };
    if (video.fmp4.length && audio.fmp4.length && fmp4) hlsProfile('mp4', video.fmp4, audio.fmp4);
    if (video.ts.length && audio.ts.length) hlsProfile('ts', video.ts, audio.ts);
    // webOS plays FLAC, Safari Opus, in two channels only: a profile of their own.
    const narrow = (codec: string) => {
        const cond2 = [cond('AudioChannels', 'LessThanEqual', '2')];
        const split: (TranscodingProfile & { ApplyConditions?: ProfileCondition[] })[] = [];
        for (const t of out.filter((o) => o.Type === 'Video' && o.AudioCodec?.split(',').includes(codec))) {
            split.push({ ...t, AudioCodec: codec, ApplyConditions: cond2 });
            t.AudioCodec = t.AudioCodec!.split(',').filter((c) => c !== codec).join(',');
        }
        out.push(...split);
    };
    if (web0s) narrow('flac');
    if (safari && b.major >= 17 && b.can('audio/x-caf; codecs="opus"', b.audioEl)) narrow('opus');
    return out;
}

// The PS4 and Tizen TVs with a Full HD panel cap the video bitrate, as jellyfin-web asks the platform.
const videoCap = () => {
    if (b.ps4) return 8000000;
    try {
        return tizen && !(window as unknown as { webapis: { productinfo: { isUdPanelSupported(): boolean } } }).webapis.productinfo.isUdPanelSupported() ? 20000000 : 0;
    } catch {
        return 0;
    }
};

const channels0 = (s: Settings) => (s.channels > 0 ? s.channels : b.channels);

function levels() {
    let h264Level = 42;
    if (tizen || web0s || b.can('video/mp4; codecs="avc1.640833"')) h264Level = 51;
    if (b.can('video/mp4; codecs="avc1.640834"')) h264Level = 52;
    let h264Profiles = 'high|main|baseline|constrained baseline';
    if (b.can('video/mp4; codecs="avc1.6e0033"') && !safari && !ios && !web0s && !edge && !mobile && !tizen) h264Profiles += '|high 10';
    let hevcLevel = 120;
    let hevcProfiles = 'main';
    for (const [profile, level] of [['1', 123], ['2', 123], ['2', 153], ['2', 183], ['2', 186]] as const) {
        const spec = `${profile}.4.L${level}`;
        if (b.hevcLevel(spec)) hevcLevel = level, hevcProfiles = profile === '2' ? 'main|main 10' : hevcProfiles;
    }
    let av1Level = 15;
    for (const n of [16, 17, 18, 19]) if (b.av1Level(n)) av1Level = n;
    return { h264Level, h264Profiles, hevcLevel, hevcProfiles, av1Level };
}

function codecProfiles(s: Settings): CodecProfile[] {
    const out: CodecProfile[] = [];
    const aac = [
        ...(b.can('video/mp4; codecs="avc1.640029, mp4a.40.5"') ? [] : [cond('AudioProfile', 'NotEquals', 'HE-AAC')]),
        ...(secondaryAudio ? [] : [cond('IsSecondaryAudio', 'Equals', 'false')]),
    ];
    if (aac.length) out.push({ Type: 'VideoAudio', Codec: 'aac', Conditions: aac });
    const channels = s.channels > 0 ? [cond('AudioChannels', 'LessThanEqual', String(channels0(s)))] : [];
    if (channels.length) out.push({ Type: 'Audio', Conditions: channels });
    const globalAudio = [...channels, ...(secondaryAudio ? [] : [cond('IsSecondaryAudio', 'Equals', 'false')])];
    if (globalAudio.length) out.push({ Type: 'VideoAudio', Conditions: globalAudio });
    const twoChannels = [cond('AudioChannels', 'LessThanEqual', '2')];
    if (web0s) out.push({ Type: 'VideoAudio', Codec: 'flac', Conditions: twoChannels });
    if (safari && b.major >= 17) out.push({ Type: 'VideoAudio', Codec: 'opus', Conditions: twoChannels });
    const l = levels();
    const sdr = 'SDR';
    const webOsNoDv = web0s && !b.doVi;
    let hevcRanges = sdr;
    let vp9Ranges = sdr;
    let av1Ranges = sdr;
    if (b.tizenVersion >= 3 || webOsNoDv) hevcRanges += '|DOVIWithSDR';
    const fallbackDv = '|DOVIWithHDR10|DOVIWithHDR10Plus|DOVIWithEL|DOVIWithELHDR10Plus|DOVIInvalid';
    if (b.hdr10) {
        hevcRanges += '|HDR10|HDR10Plus', vp9Ranges += '|HDR10|HDR10Plus', av1Ranges += '|HDR10|HDR10Plus';
        if (b.tizenVersion >= 3 || webOsNoDv) hevcRanges += fallbackDv, av1Ranges += fallbackDv;
        hevcRanges += '|HLG', vp9Ranges += '|HLG', av1Ranges += '|HLG';
        if (b.tizenVersion >= 3 || webOsNoDv) hevcRanges += '|DOVIWithHLG';
    }
    if (b.doVi) {
        if (b.can('video/mp4; codecs="dvh1.05.06"')) hevcRanges += '|DOVI';
        if (b.can('video/mp4; codecs="dvh1.08.06"')) hevcRanges += '|DOVIWithHDR10|DOVIWithHLG|DOVIWithSDR|DOVIWithHDR10Plus';
        if (b.can('video/mp4; codecs="dav1.10.06"')) av1Ranges += '|DOVI|DOVIWithHDR10|DOVIWithHLG|DOVIWithSDR|DOVIWithHDR10Plus';
    }
    const anamorphic = b.tizenVersion >= 6 || b.web0sVersion >= 5 || chrome || firefox || safari || edge || ios || android;
    const notInterlaced = !tizen && !web0s;
    const notAnamorphic = anamorphic ? [] : [cond('IsAnamorphic', 'NotEquals', 'true')];
    const interlaced = notInterlaced ? [cond('IsInterlaced', 'NotEquals', 'true')] : [];
    const cap = videoCap();
    const bitrate = cap ? [cond('VideoBitrate', 'LessThanEqual', String(cap), true)] : [];
    const h264 = [cond('VideoProfile', 'EqualsAny', l.h264Profiles), cond('VideoRangeType', 'EqualsAny', sdr), cond('VideoLevel', 'LessThanEqual', String(l.h264Level)), ...notAnamorphic, ...interlaced, ...bitrate];
    // On iOS 12 and older, the TS and fMP4 H.264 stop at level 4.2.
    if (ios && b.iosVersion < 13) for (const Container of ['ts', 'mp4']) out.push({ Type: 'Video', Codec: 'h264', Container, Conditions: [...h264.filter((c) => c.Property !== 'VideoLevel'), cond('VideoLevel', 'LessThanEqual', '42')] });
    if (safari && s.hi10p) out.push({ Type: 'Video', Container: 'hls', SubContainer: 'mp4', Codec: 'h264', Conditions: [cond('VideoProfile', 'EqualsAny', `${l.h264Profiles}|high 10`)] });
    out.push({ Type: 'Video', Codec: 'h264', Conditions: h264 });
    if (web0s && b.doVi) out.push({ Type: 'Video', Container: `-${(b.web0sVersion >= 25 ? ['mp4', 'ts', 'mkv'] : ['mp4', 'ts']).join(',')}`, Codec: 'hevc', Conditions: [cond('VideoRangeType', 'EqualsAny', hevcRanges.split('|').filter((v) => !v.startsWith('DOVI')).join('|'))] });
    const safariHevc = safari ? [cond('VideoCodecTag', 'EqualsAny', 'hvc1|dvh1', true), cond('VideoFramerate', 'LessThanEqual', '60', true)] : [];
    out.push({ Type: 'Video', Codec: 'hevc', Conditions: [cond('VideoProfile', 'EqualsAny', l.hevcProfiles), cond('VideoRangeType', 'EqualsAny', hevcRanges), cond('VideoLevel', 'LessThanEqual', String(l.hevcLevel)), ...notAnamorphic, ...interlaced, ...safariHevc, ...bitrate] });
    out.push({ Type: 'Video', Codec: 'vp9', Conditions: [cond('VideoRangeType', 'EqualsAny', vp9Ranges)] });
    out.push({ Type: 'Video', Codec: 'av1', Conditions: [cond('VideoProfile', 'EqualsAny', 'main'), cond('VideoRangeType', 'EqualsAny', av1Ranges), cond('VideoLevel', 'LessThanEqual', String(l.av1Level)), ...notAnamorphic, ...bitrate] });
    if (cap) out.push({ Type: 'Video', Conditions: [cond('VideoBitrate', 'LessThanEqual', String(cap))] });
    return out;
}

// Burn-in settings shrink what the page draws itself: vtt, then ass and ssa, then PGS and VobSub when the canvas renders them.
function subtitleProfiles(s: Settings, text: boolean): SubtitleProfile[] {
    const burn = s.burnIn.toLowerCase();
    if (burn === 'all') return [];
    const out: SubtitleProfile[] = text ? [{ Format: 'vtt', Method: 'External' }] : [];
    if (burn !== 'allcomplexformats') out.push({ Format: 'ass', Method: 'External' }, { Format: 'ssa', Method: 'External' });
    if (s.pgs && !!document.createElement('canvas').getContext?.('2d') && burn !== 'allcomplexformats' && burn !== 'onlyimageformats') {
        out.push({ Format: 'pgssub', Method: 'External' }, { Format: 'vobsub', Container: 'mks', Method: 'External' });
    }
    return out;
}

// jellyfin-web's apphost.js: the width cap, then the preferred transcode codecs first.
type Profile = DeviceProfile & { MaxStaticBitrate?: number; MusicStreamingTranscodingBitrate?: number; ResponseProfiles?: { Type: string; Container: string; MimeType: string }[] };

function adjust(s: Settings, profile: Profile) {
    if (s.width) {
        const width = cond('Width', 'LessThanEqual', String(s.width));
        if (s.limitRes) profile.CodecProfiles?.push({ Type: 'Video', Conditions: [width] });
        for (const t of profile.TranscodingProfiles ?? []) if (t.Type === 'Video') t.Conditions = [...(t.Conditions ?? []).filter((c) => c.Property !== 'Width'), width];
    }
    const first = (list: string | null | undefined, codec: string) => (codec && list?.split(',').includes(codec) ? [codec, ...list.split(',').filter((c) => c !== codec)].join(',') : list);
    for (const t of profile.TranscodingProfiles ?? []) {
        if (t.Type !== 'Video') continue;
        t.VideoCodec = first(t.VideoCodec, s.preferVideo);
        t.AudioCodec = first(t.AudioCodec, s.preferAudio);
    }
    return profile;
}

/** The profile this screen sends with its PlaybackInfo request. */
export function deviceProfile(s: Settings): Profile {
    const audio = audioCodecs(s);
    const video = videoCodecs();
    const DirectPlayProfiles = directPlay(s, audio, video);
    const TranscodingProfiles = transcoding(s, audio, video, DirectPlayProfiles);
    const text = tizen || (b.video as { textTracks?: unknown }).textTracks != null;
    return adjust(s, {
        MaxStreamingBitrate: 120000000,
        MaxStaticBitrate: 100000000,
        MusicStreamingTranscodingBitrate: 384000,
        DirectPlayProfiles,
        TranscodingProfiles,
        ContainerProfiles: b.tizenVersion < 6.5 && tizen ? [{ Type: 'Video', Conditions: [cond('NumStreams', 'LessThanEqual', '32')] }] : [],
        CodecProfiles: codecProfiles(s),
        SubtitleProfiles: subtitleProfiles(s, text),
        ResponseProfiles: [{ Type: 'Video', Container: 'm4v', MimeType: 'video/mp4' }],
    });
}
