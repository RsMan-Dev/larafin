import { For } from 'solid-js';
import Dialog from '../../molecules/Dialog';
import { type Settings as Values, change, settings } from './settings';

const NUMBERS: [keyof Values, string][] = [
    ['minDelaySpeedToSync', 'Délai minimum pour SpeedToSync (ms)'],
    ['maxDelaySpeedToSync', 'Délai maximum pour SpeedToSync (ms)'],
    ['speedToSyncDuration', 'Durée de SpeedToSync (ms)'],
    ['minDelaySkipToSync', 'Délai minimum pour SkipToSync (ms)'],
    ['extraTimeOffset', 'Décalage de temps supplémentaire (ms)'],
];
const FLAGS: [keyof Values, string][] = [
    ['useSpeedToSync', 'Utiliser SpeedToSync'],
    ['useSkipToSync', 'Utiliser SkipToSync'],
];
const box = 'flex items-center justify-between space-x-4 py-1.5 text-sm';

/** SyncPlay's drift-correction settings, saved at once. */
export default function Settings(props: { onClose: () => void }) {
    return (
        <Dialog title="Paramètres SyncPlay" onClose={props.onClose}>
            <p class="mb-2 text-xs text-muted">Correction de la dérive de lecture</p>
            <ul>
                <For each={FLAGS}>
                    {([key, label]) => (
                        <li>
                            <label class={box}>
                                {label}
                                <input type="checkbox" class="focusable" checked={settings[key] as boolean} onChange={(e) => change(key, e.currentTarget.checked as never)} />
                            </label>
                        </li>
                    )}
                </For>
                <For each={NUMBERS}>
                    {([key, label]) => (
                        <li>
                            <label class={box}>
                                {label}
                                <input
                                    type="number"
                                    class="field w-24 text-right"
                                    value={settings[key] as number}
                                    onChange={(e) => change(key, (Number(e.currentTarget.value) || 0) as never)}
                                />
                            </label>
                        </li>
                    )}
                </For>
            </ul>
            <button type="button" class="btn mt-4 ml-auto block" data-nav onClick={props.onClose}>
                Fermer
            </button>
        </Dialog>
    );
}
