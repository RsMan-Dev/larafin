import { For } from 'solid-js';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import { type Settings as Values, change, settings } from './settings';
import { t } from '../../../lib/i18n';

const NUMBERS: [keyof Values, string][] = [
    ['minDelaySpeedToSync', 'app.syncplay.speedMin'],
    ['maxDelaySpeedToSync', 'app.syncplay.speedMax'],
    ['speedToSyncDuration', 'app.syncplay.speedDuration'],
    ['minDelaySkipToSync', 'app.syncplay.skipMin'],
    ['extraTimeOffset', 'app.syncplay.extraOffset'],
];
const FLAGS: [keyof Values, string][] = [
    ['useSpeedToSync', 'app.syncplay.useSpeed'],
    ['useSkipToSync', 'app.syncplay.useSkip'],
];
const box = 'flex items-center justify-between space-x-4 py-1.5 text-sm';

/** SyncPlay's drift-correction settings, saved at once. */
export default function Settings(props: { onClose: () => void }) {
    return (
        <Dialog title={t('app.syncplay.settings')} onClose={props.onClose}>
            <p class="mb-2 text-xs text-muted">{t('app.syncplay.drift')}</p>
            <ul>
                <For each={FLAGS}>
                    {([key, label]) => (
                        <li>
                            <CheckField label={t(label)} checked={settings[key] as boolean} onChange={(v) => change(key, v as never)} />
                        </li>
                    )}
                </For>
                <For each={NUMBERS}>
                    {([key, label]) => (
                        <li>
                            <label class={box}>
                                {t(label)}
                                <input
                                    type="number"
                                    class="w-24 text-right"
                                    value={settings[key] as number}
                                    onChange={(e) => change(key, (Number(e.currentTarget.value) || 0) as never)}
                                />
                            </label>
                        </li>
                    )}
                </For>
            </ul>
            <button type="button" class="mt-4 ml-auto block" data-nav onClick={props.onClose}>
                {t('common.close')}
            </button>
        </Dialog>
    );
}
