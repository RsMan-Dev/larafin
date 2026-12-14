// Checks one language against French: node scripts/check-lang.mjs <lang>. Same keys, same {params}, the plural forms of that language.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import yaml from 'js-yaml';

const lang = process.argv[2];
if (!lang) throw new Error('usage: node scripts/check-lang.mjs <lang>');
const categories = new Intl.PluralRules(lang).resolvedOptions().pluralCategories;
const PLURAL = new Set(['zero', 'one', 'two', 'few', 'many', 'other']);
const params = (s) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort().join(',');
const errors = [];

function compare(source, target, path, file) {
    if (typeof source === 'string') {
        if (typeof target !== 'string' || !target.trim()) return errors.push(`${file}: ${path} missing`);
        if (params(source) !== params(target)) errors.push(`${file}: ${path} params {${params(source)}} != {${params(target)}}`);
        return;
    }
    if (typeof target !== 'object' || target === null) return errors.push(`${file}: ${path} missing`);
    const keys = Object.keys(source);
    if (keys.length && keys.every((k) => PLURAL.has(k))) {
        const want = params(Object.values(source)[0]);
        for (const c of categories) if (typeof target[c] !== 'string' || params(target[c]) !== want) errors.push(`${file}: ${path}.${c} missing or params differ`);
        return;
    }
    for (const k of keys) compare(source[k], target[k], path ? `${path}.${k}` : k, file);
    for (const k of Object.keys(target)) if (!(k in source)) errors.push(`${file}: ${path ? `${path}.` : ''}${k} not in French`);
}

const pairs = [
    ...readdirSync('lang').filter((f) => f.endsWith('.fr.yml')).map((f) => [`lang/${f}`, `lang/${f.replace('.fr.yml', `.${lang}.yml`)}`]),
    ...readdirSync('extensions').filter((d) => existsSync(`extensions/${d}/lang.fr.yml`)).map((d) => [`extensions/${d}/lang.fr.yml`, `extensions/${d}/lang.${lang}.yml`]),
];
for (const [fr, target] of pairs) {
    if (!existsSync(target)) { errors.push(`${target}: missing file`); continue; }
    compare(yaml.load(readFileSync(fr, 'utf8')) ?? {}, yaml.load(readFileSync(target, 'utf8')) ?? {}, '', target);
}
console.log(errors.length ? errors.join('\n') : `${lang}: ok (${pairs.length} files)`);
process.exit(errors.length ? 1 : 0);
