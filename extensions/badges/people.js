const YEAR_MS = 31557600000;

const COUNTRIES = [
    ['us', 'USA', 'US', 'United States', 'United States of America'],
    ['gb', 'UK', 'United Kingdom', 'Great Britain', 'England', 'Scotland', 'Wales', 'Northern Ireland'],
    ['fr', 'France'], ['de', 'Germany'], ['it', 'Italy'], ['es', 'Spain'], ['pt', 'Portugal'], ['ca', 'Canada'],
    ['au', 'Australia'], ['nz', 'New Zealand'], ['jp', 'Japan'], ['cn', 'China'], ['kr', 'South Korea', 'Korea'],
    ['in', 'India'], ['ru', 'Russia'], ['br', 'Brazil'], ['mx', 'Mexico'], ['ar', 'Argentina'], ['nl', 'Netherlands'],
    ['be', 'Belgium'], ['ch', 'Switzerland'], ['at', 'Austria'], ['se', 'Sweden'], ['no', 'Norway'], ['dk', 'Denmark'],
    ['fi', 'Finland'], ['ie', 'Ireland'], ['pl', 'Poland'], ['cz', 'Czech Republic'], ['hu', 'Hungary'],
    ['gr', 'Greece'], ['tr', 'Turkey'], ['il', 'Israel'], ['eg', 'Egypt'], ['za', 'South Africa'], ['ng', 'Nigeria'],
    ['ma', 'Morocco'], ['ir', 'Iran'], ['ua', 'Ukraine'], ['ro', 'Romania'], ['bg', 'Bulgaria'], ['rs', 'Serbia'],
    ['hr', 'Croatia'], ['sk', 'Slovakia'], ['si', 'Slovenia'], ['hk', 'Hong Kong'], ['tw', 'Taiwan'], ['th', 'Thailand'],
    ['vn', 'Vietnam'], ['ph', 'Philippines'], ['id', 'Indonesia'], ['my', 'Malaysia'], ['sg', 'Singapore'],
    ['cl', 'Chile'], ['co', 'Colombia'], ['pe', 'Peru'], ['cu', 'Cuba'], ['jm', 'Jamaica'], ['pk', 'Pakistan'],
];
const COUNTRY = new Map();
COUNTRIES.forEach(([code, ...names]) => names.forEach((name) => COUNTRY.set(name.toLowerCase(), code)));

const chip = (cls, text) => Object.assign(document.createElement('span'), { className: `badge-chip ${cls}`, textContent: text });

function ageChip(item, t) {
    const born = item.PremiereDate ? new Date(item.PremiereDate) : null;
    if (!born || isNaN(born)) return null;
    const died = item.EndDate ? new Date(item.EndDate) : null;
    const years = Math.floor(((died || new Date()) - born) / YEAR_MS);
    if (years < 0) return null;
    return died ? chip('badge-dead', `† ${t('people.years', { count: years })}`) : chip('badge-person-age', t('people.years', { count: years }));
}

function birthplaceChip(item) {
    const place = (item.ProductionLocations || [])[0];
    if (!place) return null;
    const parts = place.split(',');
    const country = COUNTRY.get(parts[parts.length - 1].trim().toLowerCase());
    const box = chip('badge-birthplace', '');
    if (country) {
        const img = Object.assign(document.createElement('img'), { className: 'badge-flag', src: `https://flagcdn.com/w40/${country}.png` });
        img.onerror = () => img.remove();
        box.append(img);
    }
    box.append(place);
    return box;
}

export default {
    key: 'people',
    corner: 'tl',
    fields: ['PremiereDate', 'EndDate', 'ProductionLocations'],
    types: ['Person'],
    episode: false,
    chips(item, settings, { host }) {
        if (settings.people === false) return [];
        return [ageChip(item, host.t), birthplaceChip(item)].filter(Boolean);
    },
};
