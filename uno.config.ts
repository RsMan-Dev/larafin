import { defineConfig, presetWind3, transformerDirectives } from 'unocss';

export default defineConfig({
    // Lazy page chunks are transformed after the CSS is emitted: scan the sources directly.
    content: { filesystem: ['resources/js/**/*.{ts,tsx}', 'extensions/*/client.js'] },
    presets: [presetWind3()],
    transformers: [transformerDirectives()],
    // Old Android WebViews (Jellyfin app): no `inset` shorthand before Chromium 87, no `in oklch` interpolation before 111.
    postprocess: (u) => {
        const i = u.entries.findIndex(([k]) => k === 'inset'); // entries must be changed in place
        if (i >= 0)
            u.entries.splice(
                i,
                1,
                ...['top', 'right', 'bottom', 'left'].map((s): [string, string | number | undefined] => [
                    s,
                    u.entries[i][1],
                ]),
            );

        // grid `gap` arrived in Chromium 66: keep the `grid-gap` alias in front of it
        const g = u.entries.findIndex(([k]) => k === 'gap' || k === 'column-gap' || k === 'row-gap');
        if (g >= 0) u.entries.splice(g, 0, [`grid-${u.entries[g][0]}`, u.entries[g][1]]);

        // old Android WebViews (Chrome < 65) drop space-separated rgb(); write the comma form
        for (const e of u.entries)
            if (typeof e[1] === 'string')
                e[1] = e[1].replace(/rgba?\((\d+) (\d+) (\d+)(?: ?\/ ?([^)]+))?\)/g, (_, r, g, b, a) =>
                    a ? `rgba(${r},${g},${b},${a})` : `rgb(${r},${g},${b})`,
                );
    },
    // With the arrows the ring alone marks the focus: hover and focus effects belong to the pointer (input/nav.ts sets data-pointer).
    // focus-within is left as is: it reveals controls the arrows reach.
    variants: [
        {
            name: 'pointer',
            order: -1,
            match: (matcher) => {
                const m = /^(group-)?(hover|focus):/.exec(matcher);
                if (!m) return undefined;
                return {
                    matcher: matcher.slice(m[0].length),
                    selector: (s) => (m[1] ? `html[data-pointer] .group:${m[2]} ${s}` : `html[data-pointer] ${s}:${m[2]}`),
                };
            },
        },
    ],
    rules: [
        [
            /^bg-gradient-to-([trbl])$/,
            ([, d]) => ({
                '--un-gradient-shape': `to ${{ t: 'top', r: 'right', b: 'bottom', l: 'left' }[d]}`,
                '--un-gradient': 'var(--un-gradient-shape), var(--un-gradient-stops)',
                'background-image': 'linear-gradient(var(--un-gradient))',
            }),
        ],
    ],
    theme: {
        // Off once lib/utilityVars.ts has registered the variables; still on for browsers that cannot.
        preflightRoot: ['html:not(.registered) *,html:not(.registered) ::before,html:not(.registered) ::after', 'html:not(.registered) ::backdrop'],
        fontFamily: {
            sans: 'var(--font)',
        },
        // Set per theme in app.css (`html[data-theme]`) as `r,g,b`: old WebViews read rgba() with commas only.
        colors: {
            accent: {
                DEFAULT: 'rgba(var(--c-accent),%alpha)',
                strong: 'rgba(var(--c-accent-strong),%alpha)',
                deep: 'rgba(var(--c-accent-deep),%alpha)',
                on: 'rgba(var(--c-on-accent),%alpha)',
            },
            play: { DEFAULT: 'rgba(var(--c-play),%alpha)', edge: 'rgba(var(--c-play-edge),%alpha)' },
            badge: 'rgba(var(--c-badge),%alpha)',
            ink: 'rgba(var(--c-ink),%alpha)',
            panel: 'rgba(var(--c-panel),%alpha)',
            header: 'rgba(var(--c-header),%alpha)',
            raised: 'rgba(var(--c-raised),%alpha)',
            muted: 'rgba(var(--c-muted),%alpha)',
            soft: 'rgba(var(--c-soft),%alpha)',
            line: 'rgba(var(--c-line),%alpha)',
            edge: 'rgba(var(--c-edge),%alpha)',
            fg: 'rgba(var(--c-fg),%alpha)',
            veil: 'rgba(var(--c-veil),%alpha)',
        },
    },
});
