import { defineConfig, presetWind3, transformerDirectives } from 'unocss';

export default defineConfig({
    // Lazy page chunks are transformed after the CSS is emitted: scan the sources directly.
    content: { filesystem: ['resources/js/**/*.{ts,tsx}'] },
    presets: [presetWind3()],
    transformers: [transformerDirectives()],
    // Old Android WebViews (Jellyfin app): no `inset` shorthand before Chromium 87, no `in oklch` interpolation before 111.
    postprocess: (u) => {
        const i = u.entries.findIndex(([k]) => k === 'inset'); // entries must be changed in place
        if (i >= 0) u.entries.splice(i, 1, ...['top', 'right', 'bottom', 'left'].map((s): [string, string | number | undefined] => [s, u.entries[i][1]]));

        // old Android WebViews (Chrome < 65) drop space-separated rgb(); write the comma form
        for (const e of u.entries) if (typeof e[1] === 'string') e[1] = e[1].replace(/rgba?\((\d+) (\d+) (\d+)(?: ?\/ ?([^)]+))?\)/g, (_, r, g, b, a) => (a ? `rgba(${r},${g},${b},${a})` : `rgb(${r},${g},${b})`));
    },
    rules: [
        [/^bg-gradient-to-([trbl])$/, ([, d]) => ({
            '--un-gradient-shape': `to ${({ t: 'top', r: 'right', b: 'bottom', l: 'left' })[d]}`,
            '--un-gradient': 'var(--un-gradient-shape), var(--un-gradient-stops)',
            'background-image': 'linear-gradient(var(--un-gradient))',
        })],
    ],
    theme: {
        fontFamily: {
            sans: "Inter, ui-sans-serif, system-ui, 'Segoe UI', Roboto, sans-serif, 'Apple Color Emoji', 'Noto Color Emoji'",
        },
        // ElegantFin, the theme the reference Jellyfin runs (Branding/Css)
        colors: {
            accent: { DEFAULT: '#5d55e7', strong: '#756fe2' },
            play: { DEFAULT: '#299a5d', edge: '#32a769' },
            badge: '#1f50bd',
            ink: '#111827',
            panel: '#1d2635',
            raised: '#384252',
            muted: '#9ca3af',
            soft: '#d1d5db',
            line: '#47505c',
            edge: '#31373f',
        },
    },
});
