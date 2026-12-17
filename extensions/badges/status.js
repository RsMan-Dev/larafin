// Status chip: one per card, the first rule that matches wins.
const DAY = 864e5;
const within = (date, days) => {
    const age = Date.now() - Date.parse(date);
    return age >= 0 && age <= days * DAY;
};

function text(item, settings, t) {
    const played = !!(item.UserData && item.UserData.Played);
    const premiered = within(item.PremiereDate, settings.status_new_days);
    if (premiered && item.Type === 'Movie') return t('status.newMovie');
    if (premiered && item.Type === 'Series') return t('status.newSeries');
    if (premiered && !played && (item.Type === 'Season' || item.Type === 'Episode')) return t('status.newEpisode');
    if (within(item.DateCreated, settings.status_added_days)) return t('status.justAdded');
    if (settings.status_series && item.Type === 'Series' && item.Status === 'Ended') return t('status.ended');
    if (settings.status_series && item.Type === 'Series' && item.Status === 'Continuing') return t('status.returning');
    return '';
}

export default {
    key: 'status',
    // Bottom centre, cut into the poster's lower edge (style.css).
    corner: 'bc',
    fields: ['DateCreated', 'PremiereDate', 'Status', 'UserData'],
    types: ['Movie', 'Series', 'Season', 'Episode'],
    chips(item, settings, { host }) {
        const label = text(item, settings, host.t);
        return label ? [Object.assign(document.createElement('span'), { className: 'badge-status', textContent: label })] : [];
    },
};
