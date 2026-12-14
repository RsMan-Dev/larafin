const FAMILIES = {
    'all-ages': ['G', 'TV-G', 'TV-Y', 'U', '0', 'TP', 'TOUS PUBLICS'],
    young: ['PG', 'TV-PG', 'TV-Y7', '6', '7', '10'],
    teen: ['PG-13', 'TV-14', '12', '12A', '13', '14'],
    mature: ['R', 'TV-MA', '15', '16'],
    adult: ['NC-17', '18', 'X', 'R18'],
};
const FAMILY_OF = new Map();
Object.keys(FAMILIES).forEach((family) => FAMILIES[family].forEach((rating) => FAMILY_OF.set(rating, family)));

// FSK prefixes and bare dash-numbers ('FSK-16', '-12') name the same age as the number.
export function ageFamily(rating) {
    const key = String(rating || '').trim().toUpperCase().replace(/^FSK-?/, '').replace(/^-/, '');
    return FAMILY_OF.get(key) || 'unknown';
}

const chip = (cls, text) => Object.assign(document.createElement('span'), { className: `badge-chip ${cls}`, textContent: text });

export default {
    key: 'age',
    corner: 'br',
    fields: [],
    types: ['Movie', 'Series', 'Video', 'MusicVideo'],
    episode: false,
    chips(item, settings) {
        if (settings.age !== true || !item.OfficialRating) return [];
        return [chip(`badge-age badge-age-${ageFamily(item.OfficialRating)}`, item.OfficialRating)];
    },
};
