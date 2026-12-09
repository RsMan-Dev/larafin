// The utilities' variables (`--un-rotate`, `--un-shadow`…) are reset on every element by the preflight on `*`: each element then
// carries some fifty custom properties, and the TV pays for them in the style of every card it adds.
// Registered as non-inherited properties they take the same defaults with nothing stored per element; `html.registered` turns the preflight off.
export function registerUtilityVars() {
    if (!window.CSS?.registerProperty) return;
    // Older Chromiums refuse, or treat as invalid, an empty initial value ("--un-blur: ;"): probe it before relying on it.
    try {
        CSS.registerProperty({ name: '--larafin-probe', syntax: '*', inherits: false, initialValue: '' });
    } catch {
        return;
    }
    const probe = document.createElement('i');
    probe.style.filter = 'var(--larafin-probe) brightness(.5)';
    document.documentElement.append(probe);
    const empty = getComputedStyle(probe).filter !== 'none';
    probe.remove();
    if (!empty) return;
    const rule = [...document.styleSheets]
        // A sheet from another origin refuses its rules.
        .flatMap((s) => {
            try {
                return [...s.cssRules];
            } catch {
                return [];
            }
        })
        .find((r): r is CSSStyleRule => r instanceof CSSStyleRule && r.selectorText.includes(':not(.registered)'));
    if (!rule) return;
    for (const name of rule.style) CSS.registerProperty({ name, syntax: '*', inherits: false, initialValue: rule.style.getPropertyValue(name).trim() });
    document.documentElement.classList.add('registered');
}
