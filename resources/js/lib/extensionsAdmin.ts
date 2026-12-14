import { createSignal } from 'solid-js';
import { authorization } from './api';
import type { Field, Obj } from '../components/organisms/Admin/ConfigForm';

export type Setting = { key: string; label: string; kind: string; options: string[] };
export type Listed = {
    id: string;
    name: string;
    version: string;
    description: string;
    enabled: boolean;
    builtin: boolean;
    error: string | null;
    tasks: { name: string; title: string }[];
    settings: Setting[];
    values: Obj;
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

export const fields = (settings: Setting[]): Field[] =>
    settings.map((s) => ({
        key: s.key,
        label: s.label,
        kind: (['select', 'bool', 'number', 'area'].includes(s.kind) ? s.kind : 'text') as Field['kind'],
        options: s.options.map((o) => [o, o]),
    }));
