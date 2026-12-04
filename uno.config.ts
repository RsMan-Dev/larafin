import { defineConfig, presetWind4, transformerDirectives } from 'unocss';

export default defineConfig({
    // Lazy page chunks are transformed after the CSS is emitted: scan the sources directly.
    content: { filesystem: ['resources/js/**/*.{ts,tsx}'] },
    presets: [presetWind4({ preflights: { reset: true } })],
    transformers: [transformerDirectives()],
    theme: {
        font: {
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
