import { makePersisted } from '@solid-primitives/storage';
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

// A corrupt stored value is ignored by makePersisted: the defaults stay.
export const [settings, setSettings] = makePersisted(createStore<Settings>({ ...defaults }), {
    name: KEY,
    deserialize: (raw) => ({ ...defaults, ...JSON.parse(raw) }),
});

export function change<K extends keyof Settings>(key: K, value: Settings[K]) {
    setSettings(key, value);
}
