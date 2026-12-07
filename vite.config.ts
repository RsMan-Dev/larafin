import { fileURLToPath } from 'node:url';
import laravel from 'laravel-vite-plugin';
import solid from 'vite-plugin-solid';
import uno from 'unocss/vite';
import { defineConfig, lazyPlugins } from 'vite-plus';

export default defineConfig({
    lint: {
        ignorePatterns: ['public/**', 'bootstrap/ssr/**', 'storage/**', 'target/**', 'resources/js/api/**'],
        options: { denyWarnings: true, typeAware: true, typeCheck: true },
    },
    fmt: {
        printWidth: 120,
        tabWidth: 4,
        singleQuote: true,
        ignorePatterns: ['**/*.md', 'resources/views/**', 'resources/js/api/**'],
    },
    plugins: lazyPlugins(() => [
        laravel({
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            // The Rust server uses HTTP by default.
            detectTls: false,
        }),
        solid(),
        uno(),
    ]),
    // LG OLED65CS6LA runs webOS 10.3 (Chromium 120).
    // The Jellyfin Android app renders in the system WebView, which can be years old:
    // Lightning CSS lowers syntax and adds -webkit- prefixes down to this target.
    // The generated API functions (resources/js/api) import their client by this name.
    resolve: { alias: { 'api-client': fileURLToPath(new URL('resources/js/lib/api-client.ts', import.meta.url)) } },
    build: {
        target: 'chrome120',
        cssTarget: 'chrome61',
        // The entry lists every lazy chunk it may preload: bare hashes keep it under 14 kB in brotli.
        rollupOptions: { output: { chunkFileNames: 'assets/[hash].js' } },
    },
    server: {
        host: 'localhost',
        // The app writes to storage/ and Cargo to target/: neither is a change to the frontend.
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
});
