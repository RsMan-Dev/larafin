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
            sans: "ui-sans-serif, system-ui, 'Segoe UI', Roboto, 'Helvetica Neue', sans-serif, 'Apple Color Emoji', 'Noto Color Emoji'",
        },
        colors: {
            accent: { DEFAULT: '#f2b233', strong: '#ffd34d' },
            ink: '#0f141d',
            panel: '#1d2433',
            raised: '#232b38',
            muted: '#9aa3b2',
            soft: '#c9cfdb',
            line: 'rgb(255 255 255 / 0.06)',
        },
    },
});
