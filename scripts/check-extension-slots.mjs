// Checks that each extension's client.js draws into, or filters, only what its extension.json "slots" declares: node scripts/check-extension-slots.mjs.
// The loader starts an extension when one of its declared names is drawn or filtered, so an undeclared one would never load.
import { existsSync, readdirSync, readFileSync } from 'node:fs';

const errors = [];
for (const id of readdirSync('extensions')) {
    const file = `extensions/${id}/client.js`;
    if (!existsSync(file)) continue;
    const src = readFileSync(file, 'utf8');
    const param = src.match(/export default (?:async )?function\s*\(\s*(\w+)\s*\)/)?.[1];
    if (!param) { errors.push(`${file}: no default export taking the host`); continue; }
    const used = new Set();
    for (const method of ['slot', 'filter']) {
        if (new RegExp(`\\b${param}\\.${method}\\(\\s*[^'"\\s]`).test(src)) errors.push(`${file}: ${method} name is not a literal, the check cannot read it`);
        for (const m of src.matchAll(new RegExp(`\\b${param}\\.${method}\\(\\s*(['"])([^'"]+)\\1`, 'g'))) used.add(m[2]);
    }
    if (new RegExp(`\\b${param}\\.page\\(`).test(src)) used.add(`page:${id}`);
    const declared = JSON.parse(readFileSync(`extensions/${id}/extension.json`, 'utf8')).slots ?? [];
    for (const name of used) if (!declared.includes(name)) errors.push(`${id}: "${name}" missing from extension.json "slots"`);
}
console.log(errors.length ? errors.join('\n') : 'extension slots: ok');
process.exit(errors.length ? 1 : 0);
