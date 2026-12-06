// Split hey-api's flat sdk.gen.ts into one module per tag, from the `Tag_operation` names.
import fs from 'node:fs';
const dir = process.argv[2];
const text = fs.readFileSync(`${dir}/sdk.gen.ts`, 'utf8');
const start = /\n(?:\/\*\*(?:(?!\*\/)[\s\S])*\*\/\n)?export const /;
const first = text.search(start);
const header = text.slice(0, first).replaceAll("'./", "'../");
const types = header.match(/import type \{ ([^}]+) \} from '\.\.\/types\.gen';/);
const groups = {};
for (const part of text.slice(first + 1).split(/\n\n(?=(?:\/\*\*(?:(?!\*\/)[\s\S])*\*\/\n)?export const )/)) {
    const tag = part.match(/export const ([A-Za-z0-9]+)_\w+/)?.[1];
    if (!tag) throw new Error(`no Tag_ prefix in: ${part.slice(0, 120)}`);
    (groups[tag] ??= []).push(part);
}
fs.mkdirSync(`${dir}/apis`, { recursive: true });
for (const [tag, parts] of Object.entries(groups)) {
    const body = parts.join('\n');
    const used = types[1].split(', ').filter((t) => new RegExp(`\\b${t}\\b`).test(body));
    const head = header.replace(types[0], used.length ? `import type { ${used.join(', ')} } from '../types.gen';` : '');
    fs.writeFileSync(`${dir}/apis/${tag}.ts`, `${head}\n${body}`);
}
fs.rmSync(`${dir}/sdk.gen.ts`);
console.log(Object.keys(groups).length, 'modules');
