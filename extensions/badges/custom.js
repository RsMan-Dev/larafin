const chip = (cls, text) => Object.assign(document.createElement('span'), { className: `badge-chip ${cls}`, textContent: text });

// One `tag=Label` per line; lines without a tag or a label are ignored.
function rulesOf(text) {
    return String(text || '').split('\n').reduce((rules, line) => {
        const at = line.indexOf('=');
        const tag = line.slice(0, Math.max(at, 0)).trim().toLowerCase();
        const label = line.slice(at + 1).trim();
        if (at > 0 && tag && label) rules.push({ tag, label });
        return rules;
    }, []);
}

export default {
    key: 'custom',
    corner: 'tl',
    fields: ['Tags'],
    types: ['Movie', 'Series', 'Episode', 'Season', 'Video', 'MusicVideo'],
    episode: false,
    chips(item, settings) {
        if (settings.custom !== true) return [];
        const tags = (item.Tags || []).map((t) => String(t).toLowerCase());
        return rulesOf(settings.custom_rules)
            .filter((rule) => tags.indexOf(rule.tag) >= 0)
            .map((rule) => chip('badge-custom', rule.label));
    },
};
