// Status chip: one per card, the first rule that matches wins.
const DAY = 864e5;
const within = (date, days) => {
    const age = Date.now() - Date.parse(date);
    return age >= 0 && age <= days * DAY;
};

function text(item, settings) {
    const played = !!(item.UserData && item.UserData.Played);
    const premiered = within(item.PremiereDate, settings.status_new_days);
    if (premiered && item.Type === 'Movie') return 'New Movie';
    if (premiered && item.Type === 'Series') return 'New Series';
    if (premiered && !played && (item.Type === 'Season' || item.Type === 'Episode')) return 'New Episode';
    if (within(item.DateCreated, settings.status_added_days)) return 'Just Added';
    if (item.Type === 'Series' && item.Status === 'Ended') return 'Ended';
    if (item.Type === 'Series' && item.Status === 'Continuing') return 'Returning';
    return '';
}

export default {
    key: 'status',
    corner: 'tr',
    fields: ['DateCreated', 'PremiereDate', 'Status', 'UserData'],
    types: ['Movie', 'Series', 'Season', 'Episode'],
    chips(item, settings) {
        const label = text(item, settings);
        return label ? [Object.assign(document.createElement('span'), { className: 'badge-status', textContent: label })] : [];
    },
};
