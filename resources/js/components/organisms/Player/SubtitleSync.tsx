import { OFFSET_MAX, OFFSET_STEP, offsetAt } from '../../../player/offset';
import { t, number } from '../../../lib/i18n';
import { onMount } from 'solid-js';

/** Bar above the OSD that delays or advances the subtitles, in seconds. */
export default function SubtitleSync(props: { value: number; onChange: (sec: number) => void; onClose: () => void }) {
    let range!: HTMLInputElement;
    // Opened from a menu: the remote lands on the slider, not left on the OSD below.
    onMount(() => range.focus());
    return (
        <div
            role="dialog"
            aria-label={t('player.sync.title')}
            class="popover absolute inset-x-0 bottom-40 mx-auto flex w-[32rem] max-w-[90vw] items-center space-x-3"
        >
            <button type="button" data-nav class="bare focusable h-12 w-12 rounded" aria-label={t('player.sync.earlier')} onClick={() => props.onChange(offsetAt(props.value - OFFSET_STEP))}>
                -
            </button>
            <input
                ref={range}
                type="range"
                data-nav
                class="focusable flex-1"
                min={-OFFSET_MAX}
                max={OFFSET_MAX}
                step={OFFSET_STEP}
                value={props.value}
                onInput={(e) => props.onChange(offsetAt(Number(e.currentTarget.value)))}
            />
            <button type="button" data-nav class="bare focusable h-12 w-12 rounded" aria-label={t('player.sync.later')} onClick={() => props.onChange(offsetAt(props.value + OFFSET_STEP))}>
                +
            </button>
            <span class="w-20 text-right">{t('player.units.seconds', { value: number(props.value, { minimumFractionDigits: 1, maximumFractionDigits: 1, signDisplay: 'exceptZero' }) })}</span>
            <button type="button" data-nav class="bare focusable h-12 rounded px-4" onClick={props.onClose}>
                {t('common.close')}
            </button>
        </div>
    );
}
