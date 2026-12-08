// Fails when the front shows text without a translation key, or a key is missing from a language.
// Usage: node tools/i18n-check.mjs [dir-or-file…]  (default: resources/js and extensions/*/client.js)
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join } from 'node:path';
import { load } from 'js-yaml';

const ROOT = new URL('..', import.meta.url).pathname;
const SKIP = /resources\/js\/api\//;
const walk = (path) =>
    statSync(path).isDirectory() ? readdirSync(path).flatMap((f) => walk(join(path, f))) : /\.(tsx?|js)$/.test(path) && !SKIP.test(path) ? [path] : [];
const targets = process.argv.slice(2).length
    ? process.argv.slice(2).map((p) => join(ROOT, p))
    : [join(ROOT, 'resources/js'), ...readdirSync(join(ROOT, 'extensions')).map((e) => join(ROOT, 'extensions', e, 'client.js'))].filter((p) => {
          try { return statSync(p); } catch { return false; }
      });

const WORD = /\p{L}{2,}/u;
const RULES = [
    // JSX text between tags: `>Bonjour<`, `}Bonjour<`.
    [/[>}]([^<>{}`]*\p{L}{2,}[^<>{}`]*)</gu, (s, line) => !/=>|&&|\|\||[;():]|\b(Promise|Array|Record|Map|Set|Partial|Pick|Omit|Accessor|Setter|Resource|ReturnType|Parameters)$/.test(s.trim()) && !/^\s*(\/\/|\*)/.test(line)],
    // Shown attributes and props given a literal.
    [/\b(?:label|title|placeholder|aria-label|help|alt|heading|text|message|confirm)=["']([^"']*)["']/gu, () => true],
    [/\b(?:label|title|placeholder|help|heading|text|message|confirm|ariaLabel):\s*["'`]([^"'`]*)["'`]/gu, () => true],
    // Any literal with a French letter or a typographic quote: French prose.
    [/["'`]([^"'`\n]*[éèêàùçôîœ«»’][^"'`\n]*)["'`]/gu, (s, line) => !/^\s*(\/\/|\*|\/\*)/.test(line)],
];

const problems = [];
const used = new Set();
for (const file of targets.flatMap(walk)) {
    const text = readFileSync(file, 'utf8');
    text.split('\n').forEach((line, i) => {
        for (const m of line.matchAll(/\bt\(\s*['"]([\w.-]+)['"]/g)) used.add(m[1]);
        if (/i18n-ignore/.test(line)) return;
        for (const [re, keep] of RULES)
            for (const m of line.matchAll(re)) if (WORD.test(m[1]) && keep(m[1], line)) problems.push(`${file.slice(ROOT.length)}:${i + 1}: ${m[1].trim()}`);
    });
}

// lang/<namespace>.<language>.yml: keys are `<namespace>.<path>`, compared per language.
const files = readdirSync(join(ROOT, 'lang')).filter((f) => f.endsWith('.yml'));
const langs = [...new Set(files.map((f) => f.split('.')[1]))];
const flat = (o, p = '') => Object.entries(o ?? {}).flatMap(([k, v]) => (typeof v === 'object' && !['one', 'other'].some((n) => n in v) ? flat(v, `${p}${k}.`) : [`${p}${k}`]));
const keys = Object.fromEntries(langs.map((l) => [l, new Set(files.filter((f) => f.split('.')[1] === l).flatMap((f) => flat(load(readFileSync(join(ROOT, 'lang', f), 'utf8')), `${f.split('.')[0]}.`)))]));
for (const key of used) for (const f of langs) if (!keys[f].has(key)) problems.push(`lang/*.${f}.yml: missing ${key}`);
for (const f of langs) for (const key of keys[f]) for (const g of langs) if (!keys[g].has(key)) problems.push(`lang/*.${g}.yml: missing ${key} (present in ${f})`);

for (const p of [...new Set(problems)]) console.log(p);
console.log(`${new Set(problems).size} problem(s)`);
process.exit(problems.length ? 1 : 0);
