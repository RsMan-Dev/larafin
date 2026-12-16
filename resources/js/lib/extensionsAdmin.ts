import { createSignal } from 'solid-js';
import { authorization } from './api';
import { extensionTexts, t } from './i18n';
import type { Field, Obj } from '../components/organisms/Admin/ConfigForm';

export type Setting = { key: string; label: string; kind: string; help: string; options: string[] };
export type Listed = {
    id: string;
    name: string;
    version: string;
    description: string;
    enabled: boolean;
    builtin: boolean;
    error: string | null;
    texts: string[];
    tasks: { name: string; title: string }[];
    settings: Setting[];
    values: Obj;
    filled: string[];
};

// The /extensions routes sit outside the generated client: they are not part of Jellyfin's API.
export const call = (path: string, body?: object) =>
    fetch(path, {
        method: body ? 'POST' : 'GET',
        headers: { Authorization: authorization(), 'Content-Type': 'application/json' },
        body: body && JSON.stringify(body),
    }).then((r) => {
        if (!r.ok) throw new Error(`${r.status} ${r.statusText}`);
        return r.status === 204 ? undefined : r.json();
    });

export const listExtensions = () => call('/extensions') as Promise<Listed[]>;

export const configurable = (e: Listed) => e.enabled && (e.settings.length > 0 || e.tasks.length > 0);

const [version, setVersion] = createSignal(0);
export const extensionsVersion = version;
export const extensionsChanged = () => setVersion((v) => v + 1);

const texts = new Map<string, ReturnType<typeof extensionTexts>>();

/** The text of an extension's manifest `key` in the user's language, else the manifest's own `fallback`. */
export function manifestText(e: Listed, key: string, fallback: string): string {
    const id = e.texts.join();
    const own = texts.get(id) ?? texts.set(id, extensionTexts(e.texts)).get(id)!;
    return own.has(key) ? own.t(key) : fallback;
}

export const fields = (e: Listed): Field[] =>
    e.settings.map((s) => ({
        key: s.key,
        label: manifestText(e, `manifest.settings.${s.key}.label`, s.label),
        hint: manifestText(e, `manifest.settings.${s.key}.help`, s.help),
        kind: (['select', 'bool', 'number', 'area', 'secret'].includes(s.kind) ? s.kind : 'text') as Field['kind'],
        options: s.options.map((o) => [o, manifestText(e, `manifest.settings.${s.key}.options.${o}`, o)]),
        placeholder: e.filled.includes(s.key) ? t('admin.extensions.unchanged') : undefined,
        clearable: e.filled.includes(s.key),
    }));
