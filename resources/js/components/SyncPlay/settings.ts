import { createStore } from 'solid-js/store';

/** Drift-correction settings, with jellyfin-web's defaults (delays in ms), kept in localStorage. */
export type Settings = {
    useSpeedToSync: boolean;
    minDelaySpeedToSync: number;
    maxDelaySpeedToSync: number;
    speedToSyncDuration: number;
    useSkipToSync: boolean;
    minDelaySkipToSync: number;
    extraTimeOffset: number;
};

const KEY = 'syncplay-settings';
const defaults: Settings = {
    useSpeedToSync: true,
    minDelaySpeedToSync: 60,
    maxDelaySpeedToSync: 3000,
    speedToSyncDuration: 1000,
    useSkipToSync: true,
    minDelaySkipToSync: 400,
    extraTimeOffset: 0,
};

function stored(): Settings {
    try {
        return { ...defaults, ...JSON.parse(localStorage.getItem(KEY) ?? '{}') };
    } catch {
        return defaults;
    }
}

export const [settings, setSettings] = createStore<Settings>(stored());

export function change<K extends keyof Settings>(key: K, value: Settings[K]) {
    setSettings(key, value);
    localStorage.setItem(KEY, JSON.stringify(settings));
}
