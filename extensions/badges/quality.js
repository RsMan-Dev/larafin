// Quality chips: one for the picture (resolution and range), one for the sound (channels and codec), then the optional ones.
// Pure label functions are exported for the test; nothing here touches `document` until `chips` runs.

const RES = [
    [(w, h) => (h >= 3000 && (w >= 5000 || w <= 0)) || w >= 7000, '8K'],
    [(w, h) => (h >= 1550 && (w >= 2700 || w <= 0)) || w >= 3500, '4K'],
    [(w, h) => h >= 1250, '1440p'],
    [(w, h) => h >= 1000 || w >= 1800, '1080p'],
    [(w, h) => h >= 700 || w >= 1200, '720p'],
    [(w, h) => h >= 528, '576p'],
    [(w, h) => h >= 400 || w >= 640, '480p'],
];
const SOURCES = [
    ['remux', 'REMUX'], ['bluray|blu-ray|bdrip|brrip', 'BluRay'], ['web-dl|webrip|web', 'WEB'], ['hddvd', 'HD DVD'],
    ['dvdrip|dvd', 'DVD'], ['vhs', 'VHS'], ['hdtv', 'HDTV'], ['sdtv|pdtv', 'SDTV'],
];
const EDITIONS = [
    ['director.?s.?cut', "Director's Cut"], ['extended', 'Extended'], ['unrated', 'Unrated'], ['theatrical', 'Theatrical'],
    ['remastered', 'Remastered'], ['criterion', 'Criterion'], ['uncut', 'Uncut'], ['final.?cut', 'Final Cut'],
    ['special.?edition', 'Special Edition'], ['ultimate', 'Ultimate'], ['collector.?s.?edition', "Collector's Edition"],
    ['anniversary', 'Anniversary'], ['open.?matte', 'Open Matte'],
];
const CODECS = { hevc: 'HEVC', h265: 'HEVC', h264: 'H264', avc: 'H264', av1: 'AV1', vp9: 'VP9', vc1: 'VC-1', mpeg2video: 'MPEG2', mpeg4: 'MPEG4', vvc: 'VVC' };
const RANK = [
    'TRUEHD ATMOS', 'DTS-X', 'ATMOS', 'DD+ ATMOS', 'TRUEHD', 'DTS-HD MA', 'PCM', 'FLAC', 'DTS-HD HRA', 'DTS-HD',
    'Dolby Digital+', 'DTS', 'Dolby Digital',
];
const CHANNELS = { 8: '7.1', 7: '6.1', 6: '5.1', 2: '2.0', 1: '1.0' };
const FRAMERATES = [24, 25, 30, 48, 50, 60];
const ASPECTS = [[4 / 3, '4:3'], [16 / 9, '16:9'], [1.85, '1.85:1'], [2.35, '2.35:1'], [2.39, '2.39:1']];

// Not glued to letters on either side: "Web" in a title is not the WEB source.
const has = (text, pattern) => new RegExp(`(^|[^a-z])(${pattern})([^a-z]|$)`, 'i').test(text);

export function resolution(video) {
    let w = video.Width || 0;
    let h = video.Height || 0;
    if (w > 0 && h > w) [w, h] = [h, w];
    const hit = RES.find(([test]) => test(w, h));
    const label = hit ? hit[1] : 'LOW-RES';
    return video.IsInterlaced && /^(1080|576|480)p$/.test(label) ? `${label.slice(0, -1)}i` : label;
}

export function range(video) {
    const t = video.VideoRangeType && video.VideoRangeType !== 'DOVIInvalid' ? video.VideoRangeType : video.VideoRange || '';
    if (/^DOVI/.test(t)) return 'Dolby Vision';
    if (t === 'HDR10Plus') return 'HDR10+';
    if (t === 'HDR10' || t === 'HLG') return t;
    if (/^HDR/.test(t)) return 'HDR';
    return t === 'SDR' ? 'SDR' : '';
}

function codecLabel(stream) {
    const c = (stream.Codec || '').toLowerCase();
    const profile = stream.Profile || '';
    const atmos = /atmos/i.test(`${profile} ${stream.Title || ''} ${stream.DisplayTitle || ''}`);
    if (c === 'truehd') return atmos ? 'TRUEHD ATMOS' : 'TRUEHD';
    if (c === 'eac3') return atmos ? 'DD+ ATMOS' : 'Dolby Digital+';
    if (atmos) return 'ATMOS';
    if (c === 'dts') return /x/i.test(profile) ? 'DTS-X' : /MA/.test(profile) ? 'DTS-HD MA' : /HRA/.test(profile) ? 'DTS-HD HRA' : 'DTS';
    if (c === 'flac') return 'FLAC';
    if (/^pcm/.test(c)) return 'PCM';
    if (c === 'ac3') return 'Dolby Digital';
    return '';
}

// Best track first: by codec rank, then by channel count.
export function audio(streams) {
    const rank = (s) => { const i = RANK.indexOf(codecLabel(s)); return i < 0 ? RANK.length : i; };
    const best = streams
        .filter((s) => s.Type === 'Audio' && !/commentary/i.test(s.Title || ''))
        .sort((a, b) => rank(a) - rank(b) || (b.Channels || 0) - (a.Channels || 0))[0];
    if (!best) return '';
    return [codecLabel(best), CHANNELS[best.Channels] || ''].filter(Boolean).join(' ');
}

const SHORT_RANGE = { 'Dolby Vision': 'DV' };
const SHORT_AUDIO = {
    'TRUEHD ATMOS': 'Atmos', 'DD+ ATMOS': 'Atmos', ATMOS: 'Atmos', 'DTS-X': 'DTS:X', TRUEHD: 'TrueHD',
    'Dolby Digital+': 'DD+', 'Dolby Digital': 'DD', 'DTS-HD HRA': 'DTS-HD',
};

/** The sound in one tag, channels first: "5.1 DD+", "7.1 Atmos", "2.0". */
export function sound(streams) {
    const best = audio(streams);
    if (!best) return '';
    const channels = best.match(/\d\.\d$/);
    const codec = best.replace(/ ?\d\.\d$/, '');
    return [channels && channels[0], SHORT_AUDIO[codec] || codec].filter(Boolean).join(' ');
}

function runtime(item) {
    const minutes = Math.round((item.RunTimeTicks || 0) / 1e7 / 60);
    const h = Math.floor(minutes / 60);
    return h ? `${h}h ${minutes % 60}m` : minutes ? `${minutes}m` : '';
}

function aspect(video) {
    if (!video.Width || !video.Height) return '';
    const r = video.Width / video.Height;
    const hit = ASPECTS.find(([x]) => Math.abs(r - x) <= 0.02);
    return hit ? hit[1] : `${r.toFixed(2)}:1`;
}

function framerate(video) {
    const hit = FRAMERATES.find((x) => Math.abs((video.RealFrameRate || 0) - x) <= 0.15);
    return hit ? `${hit}p` : '';
}

// `series`: the card is a Series or Season, so its versions and bitrate are not shown.
export function labels(item, settings, series, t) {
    const source = (item.MediaSources || [])[0] || {};
    const streams = source.MediaStreams || [];
    const video = streams.find((s) => s.Type === 'Video');
    const file = source.Path || item.Path || item.Name || '';
    const out = [];
    const add = (text, cls) => { if (text) out.push({ text, cls }); };
    // The picture in one tag: "4K DV", "1080p HDR10", "720p".
    if (video && (settings.quality_resolution || settings.quality_range)) {
        const r = settings.quality_resolution ? resolution(video) : '';
        const hdr = settings.quality_range ? range(video) : '';
        const shown = hdr === 'SDR' && settings.quality_hide_sdr ? '' : SHORT_RANGE[hdr] || hdr;
        add([r === 'LOW-RES' ? t('quality.lowRes') : r, shown].filter(Boolean).join(' '), 'q-picture');
    }
    if (settings.quality_audio) add(sound(streams), 'q-sound');
    if (settings.quality_source) {
        const hit = SOURCES.find(([p]) => has(file, p));
        if (hit) add(hit[1], 'q-other');
    }
    if (settings.quality_special) {
        if (/imax/i.test(file.replace(/non-?imax/gi, ''))) add('IMAX', 'q-other');
        else if (video && video.Video3DFormat) add('3D', 'q-other');
    }
    if (video && settings.quality_codec) add(CODECS[(video.Codec || '').toLowerCase()] || (video.Codec || '').toUpperCase(), 'q-other');
    if (settings.quality_edition) {
        const hit = EDITIONS.find(([p]) => has(file, p));
        if (hit) add(hit[1], 'q-other');
    }
    if (video && settings.quality_runtime) add(runtime(item), 'q-other');
    if (video && settings.quality_aspect) add(aspect(video), 'q-other');
    if (video && settings.quality_framerate) add(framerate(video), 'q-other');
    if (!series && settings.quality_versions && (item.MediaSources || []).length > 1) add(t('quality.versions', { count: item.MediaSources.length }), 'q-other');
    if (!series && settings.quality_bitrate && source.Bitrate) add(t('quality.bitrate', { value: (source.Bitrate / 1e6).toFixed(1) }), 'q-other');
    return out;
}

const chip = (text, cls) => Object.assign(document.createElement('span'), { className: `badge-quality ${cls}`, textContent: text });

export default {
    key: 'quality',
    corner: 'tl',
    fields: ['MediaStreams', 'MediaSources'],
    types: ['Movie', 'Episode', 'Video', 'MusicVideo', 'Series', 'Season'],
    episode: true,
    chips(item, settings, ctx) {
        const row = Object.assign(document.createElement('div'), { className: 'badge-quality-row' });
        row.append(...labels(item, settings, !!ctx.series, ctx.host.t).map(({ text, cls }) => chip(text, cls)));
        return row.childElementCount ? [row] : [];
    },
};
