import { createResource, createRoot, createSignal, type Resource } from 'solid-js';

type Dict = { [key: string]: string | Dict };
export type Params = Record<string, string | number>;

// lang/<namespace>.<language>.yml, fetched only when that language is chosen: `admin.fr.yml` holds the `admin.*` keys.
const FILES = Object.entries(import.meta.glob<Dict>('../../../lang/*.yml', { import: 'default' })).map(([path, get]) => {
    const [namespace, lang] = path.slice(path.lastIndexOf('/') + 1, -4).split('.');
    return { namespace, lang, get };
});
const SOURCE = 'fr';
const CACHE = 'larafin-language';
export const LOCALES = [...new Set(FILES.map((f) => f.lang))];

/** The best shipped language for a tag such as `en-US`, `fr` or `` (auto: the browser's). */
export function resolve(tag: string): string {
    for (const want of [tag, ...navigator.languages].filter(Boolean)) {
        const base = want.toLowerCase().split('-')[0];
        if (LOCALES.includes(base)) return base;
    }
    return SOURCE;
}

const load = (lang: string): Promise<Dict> =>
    Promise.all(FILES.filter((f) => f.lang === lang).map(async (f) => [f.namespace, await f.get()] as const)).then(Object.fromEntries);

const state = createRoot(() => {
    const [locale, setLocale] = createSignal(resolve(localStorage.getItem(CACHE) ?? ''));
    const [dict] = createResource(locale, load);
    const [source] = createResource(() => SOURCE, load);
    return { locale, setLocale, dict, source };
});

export const locale = state.locale;

/** Switches the language from the user's display preference (`''` = auto), remembered for the next start. */
export function setLanguage(tag: string) {
    localStorage.setItem(CACHE, tag);
    // The server reads it to send the extensions' texts in this language with the first page.
    document.cookie = `${CACHE}=${encodeURIComponent(tag)}; path=/; max-age=31536000; SameSite=Lax`;
    state.setLocale(resolve(tag));
}

/** Waits for the chosen language, so the first paint is already translated. */
export const ready = () => load(state.locale()).catch(() => undefined);

// A language that failed to load reads as empty, so its texts fall back to French rather than throw.
const loaded = (dict: Resource<Dict>) => (dict.error ? undefined : dict());

const find = (dict: Dict | undefined, key: string): string | Dict | undefined =>
    key.split('.').reduce<string | Dict | undefined>((at, part) => (typeof at === 'object' ? at[part] : undefined), dict);

const plurals = new Map<string, Intl.PluralRules>();
const plural = (lang: string, n: number) =>
    (plurals.get(lang) ?? plurals.set(lang, new Intl.PluralRules(lang)).get(lang)!).select(n);

/**
 * The text of `key` in the current language, else in French; `{name}` takes `params.name`.
 * A key holding `one`/`other`… picks by `params.count`. A missing key shows itself, marked, so it is seen.
 */
export function t(key: string, params?: Params): string {
    return translate(find(loaded(state.dict), key) ?? find(loaded(state.source), key), key, params);
}

function translate(found: string | Dict | undefined, key: string, params?: Params): string {
    if (typeof found === 'object' && params?.count !== undefined) found = found[plural(state.locale(), Number(params.count))] ?? found.other;
    if (typeof found !== 'string') {
        if (import.meta.env.DEV) console.warn(`missing translation: ${key}`);
        return `⟦${key}⟧`;
    }
    return params ? found.replace(/\{(\w+)\}/g, (all, name: string) => String(params[name] ?? all)) : found;
}

/** Dates and numbers in the current language. */
export const date = (value: Date | string | number, options?: Intl.DateTimeFormatOptions) =>
    new Date(value).toLocaleDateString(state.locale(), options);
export const time = (value: Date | string | number, options?: Intl.DateTimeFormatOptions) =>
    new Date(value).toLocaleTimeString(state.locale(), options ?? { hour: '2-digit', minute: '2-digit' });
export const number = (value: number, options?: Intl.NumberFormatOptions) => value.toLocaleString(state.locale(), options);

/**
 * An extension's `t`, over its own `lang.<language>.yml` (the URLs its server announces): same rules as `t`.
 * YAML is parsed here, so js-yaml loads only when an extension ships translations.
 */
export function extensionTexts(urls: string[], strings: Record<string, unknown> = {}): { t: (key: string, params?: Params) => string; has: (key: string) => boolean; ready: Promise<unknown> } {
    const fetched = new Map<string, Promise<Dict>>();
    const get = (lang: string): Promise<Dict> => {
        // Sent with the extension's list in the request's language: no request then.
        if (strings[lang]) return Promise.resolve(strings[lang] as Dict);
        const url = urls.find((u) => u.includes(`/lang.${lang}.yml`));
        if (!url) return Promise.resolve({});
        const load = () => Promise.all([fetch(url).then((r) => r.text()), import('js-yaml')]).then(([text, yaml]) => (yaml.load(text) ?? {}) as Dict);
        return fetched.get(lang) ?? fetched.set(lang, load()).get(lang)!;
    };
    const [dict, source] = createRoot(() => [createResource(state.locale, get)[0], createResource(() => SOURCE, get)[0]]);
    // The extension starts once its texts are in: a client.js building its DOM at once would otherwise show bare keys.
    const ready = Promise.all([get(state.locale()), get(SOURCE)]).catch(() => undefined);
    const text = (key: string) => find(loaded(dict), key) ?? find(loaded(source), key);
    return { t: (key, params) => translate(text(key), key, params), has: (key) => typeof text(key) === 'string', ready };
}
