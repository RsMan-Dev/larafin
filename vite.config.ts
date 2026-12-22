import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';
import { load as yaml } from 'js-yaml';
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
    // Set here so vite-plugin-solid does not default the tests to jsdom (not installed). Tests needing a DOM opt in per file.
    test: { environment: 'node' },
    plugins: lazyPlugins(() => [
        laravel({
            input: 'resources/js/app.tsx',
            refresh: ['resources/views/**'],
            // The Rust server uses HTTP by default.
            detectTls: false,
        }),
        solid(),
        uno(),
        // Translations are YAML (lang/*.yml): each file becomes a module exporting its object.
        { name: 'yaml', transform: (code, id) => (id.endsWith('.yml') ? `export default ${JSON.stringify(yaml(code))};` : undefined) },
        // The server sends `x.js.br` or `x.js.gz` beside `x.js`: compressed once here, at the best level.
        {
            name: 'precompress',
            apply: 'build',
            writeBundle(options, bundle) {
                for (const file of Object.keys(bundle).filter((f) => /\.(js|css|svg)$/.test(f))) {
                    const path = join(options.dir ?? 'public/build', file);
                    const data = readFileSync(path);
                    writeFileSync(`${path}.br`, brotliCompressSync(data, { params: { [constants.BROTLI_PARAM_QUALITY]: 11 } }));
                    writeFileSync(`${path}.gz`, gzipSync(data, { level: 9 }));
                }
            },
        },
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
        // Small shared modules are grouped: one chunk per API call or atom would cost a request each on the first render.
        rollupOptions: {
            output: {
                chunkFileNames: 'assets/[hash].js',
                manualChunks(id) {
                    if (id.includes('/node_modules/solid-js/') || id.includes('/node_modules/@solid-primitives/')) return 'solid';
                    if (/\/resources\/js\/(api\/|lib\/api)/.test(id)) return 'api';
                    if (id.includes('/resources/js/components/atoms/')) return 'atoms';
                },
            },
        },
    },
    server: {
        host: 'localhost',
        // The app writes to storage/ and Cargo to target/: neither is a change to the frontend.
        watch: { ignored: ['**/storage/**', '**/target/**'] },
    },
});
