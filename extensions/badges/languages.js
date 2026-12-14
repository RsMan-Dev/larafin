// ISO 639 rows: codes, then the flag country (last token).
const ROWS = [
    'eng en gb', 'fre fra fr fr', 'ger deu de de', 'spa es', 'ita it', 'jpn ja jp', 'kor ko kr', 'chi zho zh cn',
    'rus ru ru', 'por pt pt', 'hin hi in', 'dut nld nl nl', 'ara ar sa', 'tha th th', 'per fas fa ir', 'pol pl pl',
    'tur tr tr', 'swe sv se', 'nor nob nno no nb nn no', 'dan da dk', 'fin fi fi', 'heb he il', 'gre ell el gr',
    'cze ces cs cz', 'hun hu hu', 'rum ron ro ro', 'ukr uk ua', 'vie vi vn', 'ind id id', 'yue hk', 'cat ca es-ct',
    'glg gl es-ga', 'baq eus eu es-pv', 'srp sr rs', 'hrv hr hr', 'bul bg bg', 'slo slk sk sk', 'slv sl si',
    'est et ee', 'lav lv lv', 'lit lt lt', 'isl is is', 'gle ga ie', 'may msa ms my', 'fil tgl tl ph',
    'ben tam tel mar pan guj kan mal in', 'urd ur pk',
];
// Regional tags whose flag differs from the base language.
const REGIONS = { 'pt-br': 'br', 'es-419': 'mx', 'zh-hant': 'tw', 'zh-hans': 'cn' };

const BY_CODE = new Map();
ROWS.forEach((row) => {
    const tokens = row.split(' ');
    const flag = tokens.pop();
    const label = (tokens.filter((t) => t.length === 2)[0] || tokens[0]).toUpperCase();
    tokens.forEach((code) => BY_CODE.set(code, { label, flag }));
});

function rowOf(code) {
    return BY_CODE.get(String(code).toLowerCase().split('-')[0]);
}

export function flagOf(code) {
    const tag = String(code || '').toLowerCase();
    if (REGIONS[tag]) return REGIONS[tag];
    const row = rowOf(tag);
    return row ? row.flag : null;
}

const chip = (cls, text) => Object.assign(document.createElement('span'), { className: `badge-chip ${cls}`, textContent: text });

function usable(stream) {
    const lang = String(stream.Language || '').toLowerCase();
    return lang !== '' && lang !== 'und' && lang !== 'zxx';
}

// One entry per flag (or per code when no flag is known), the first one wins.
function distinct(entries) {
    const seen = new Set();
    return entries.filter((entry) => {
        const key = flagOf(entry.code) || entry.code.toLowerCase();
        if (seen.has(key)) return false;
        seen.add(key);
        return true;
    });
}

function langChip(entry, codes, prefix) {
    const flag = flagOf(entry.code);
    const box = chip(codes || !flag ? 'badge-code' : 'badge-lang', '');
    if (prefix) box.append(chip('badge-prefix', prefix));
    if (codes || !flag) {
        const row = rowOf(entry.code);
        box.append(row ? row.label : String(entry.code).toUpperCase());
    } else {
        const img = Object.assign(document.createElement('img'), { className: 'badge-flag', src: `https://flagcdn.com/w40/${flag}.png` });
        img.onerror = () => img.remove();
        box.append(img);
    }
    return box;
}

// Every MediaSource's streams: the audio and subtitle tracks of a multi-version item.
function streamsOf(item) {
    const sources = item.MediaSources && item.MediaSources.length ? item.MediaSources : [item];
    return sources.reduce((all, s) => all.concat(s.MediaStreams || item.MediaStreams || []), []);
}

export default {
    key: 'languages',
    corner: 'bl',
    fields: ['MediaStreams', 'MediaSources'],
    types: ['Movie', 'Episode', 'Video', 'MusicVideo', 'Series', 'Season'],
    episode: true,
    chips(item, settings, { host }) {
        const audioOn = settings.languages_audio !== false;
        const subsOn = settings.languages_subtitles === true;
        if (!audioOn && !subsOn) return [];
        const max = settings.languages_max > 0 ? settings.languages_max : 3;
        const codes = settings.languages_style === 'codes';
        const streams = streamsOf(item);
        const out = [];
        if (audioOn) {
            const audio = distinct(streams
                .filter((s) => s.Type === 'Audio' && usable(s) && !/commentary/i.test(s.Title || ''))
                .map((s) => ({ code: s.Language })));
            if (settings.languages_count === true && audio.length === 2) out.push(chip('badge-count', host.t('languages.dual')));
            if (settings.languages_count === true && audio.length > 2) out.push(chip('badge-count', host.t('languages.multi')));
            audio.slice(0, max).forEach((entry) => out.push(langChip(entry, codes, '')));
        }
        if (subsOn) {
            const subs = distinct(streams
                .filter((s) => s.Type === 'Subtitle' && usable(s) && !s.IsForced)
                .map((s) => ({ code: s.Language, prefix: s.IsHearingImpaired || /\b(SDH|CC)\b/.test(s.Title || '') ? 'SDH' : 'CC' })));
            subs.slice(0, max).forEach((entry) => out.push(langChip(entry, codes, entry.prefix)));
        }
        return out;
    },
};
