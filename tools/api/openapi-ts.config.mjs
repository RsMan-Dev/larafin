// Generates resources/js/api from larafin's own spec (`cargo run -- route:openapi`): one module of
// flat functions per tag (`Items_show`), calling the minimal client of resources/js/lib/api-client.ts.
import { clientDefaultConfig, clientDefaultMeta, clientPluginHandler, definePluginConfig } from '@hey-api/openapi-ts';

const client = definePluginConfig({
    config: { ...clientDefaultConfig, bundle: false },
    handler: clientPluginHandler,
    ...clientDefaultMeta,
    name: 'api-client',
    output: 'client',
});

export default {
    input: './storage/openapi.json',
    output: {
        path: 'resources/js/api',
        entryFile: false,
        postProcess: [{ command: 'node', args: ['tools/api/split-tags.mjs', '{{path}}'] }],
    },
    plugins: [
        '@hey-api/typescript',
        client(),
        { name: '@hey-api/sdk', auth: false, operations: { strategy: 'flat', methodName: { casing: 'preserve' } } },
    ],
};
