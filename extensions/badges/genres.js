const chip = (cls, text) => Object.assign(document.createElement('span'), { className: `badge-chip ${cls}`, textContent: text });

export default {
    key: 'genres',
    corner: 'tr',
    fields: ['Genres'],
    types: ['Movie', 'Series', 'Season', 'Video', 'MusicVideo'],
    episode: false,
    chips(item, settings, ctx) {
        if (settings.genres !== true) return [];
        // A season without genres of its own inherits its series' ones.
        const genres = item.Genres && item.Genres.length ? item.Genres : (ctx && ctx.series && ctx.series.Genres) || [];
        const max = settings.genres_max > 0 ? settings.genres_max : 3;
        return genres.slice(0, max).map((name) => chip('badge-genre', name));
    },
};
