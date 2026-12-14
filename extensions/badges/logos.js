const chip = (cls, text) => Object.assign(document.createElement('span'), { className: `badge-chip ${cls}`, textContent: text });

// Shown when the studio has no image: short names whole, several words as initials, long single words cut.
function labelOf(name) {
    if (name.length <= 12) return name;
    const words = name.split(/\s+/).filter(Boolean);
    if (words.length > 1) return words.slice(0, 4).map((w) => w[0].toUpperCase()).join('');
    return `${name.slice(0, 11)}…`;
}

function studioChip(name) {
    const box = chip('badge-logo', '');
    const img = Object.assign(document.createElement('img'), { className: 'badge-studio', src: `/Studios/${encodeURIComponent(name)}/Images/Thumb` });
    img.onerror = () => { box.textContent = labelOf(name); };
    box.append(img);
    return box;
}

export default {
    key: 'logos',
    corner: 'bl',
    fields: ['Studios'],
    types: ['Movie', 'Series', 'Video', 'MusicVideo'],
    episode: false,
    chips(item, settings) {
        if (settings.logos !== true) return [];
        return (item.Studios || []).filter((studio) => studio.Name).slice(0, 2).map((studio) => studioChip(studio.Name));
    },
};
