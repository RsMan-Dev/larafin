const chip = (cls, text) => Object.assign(document.createElement('span'), { className: `badge-chip ${cls}`, textContent: text });

export default {
    key: 'ratings',
    corner: 'br',
    fields: [],
    types: ['Movie', 'Series', 'Video', 'MusicVideo'],
    episode: false,
    chips(item, settings) {
        if (settings.ratings === false) return [];
        const out = [];
        const community = item.CommunityRating;
        if (settings.ratings_community !== false && community != null && community >= (settings.ratings_min || 0)) {
            out.push(chip('badge-rating', `★ ${Number(community).toFixed(1)}`));
        }
        if (settings.ratings_critic !== false && item.CriticRating != null) {
            // Drawn dot instead of an emoji: TV fonts have no tomato or fresh/rotten glyph.
            const pct = Math.round(item.CriticRating);
            const box = chip('badge-rating', '');
            const dot = Object.assign(document.createElement('span'), { className: pct >= 60 ? 'badge-dot badge-fresh' : 'badge-dot badge-rotten' });
            box.append(dot, `${pct}%`);
            out.push(box);
        }
        return out;
    },
};
