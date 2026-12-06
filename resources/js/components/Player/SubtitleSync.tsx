import { OFFSET_MAX, OFFSET_STEP, offsetAt } from './offset';

/** Bar above the OSD that delays or advances the subtitles, in seconds. */
export default function SubtitleSync(props: { value: number; onChange: (sec: number) => void; onClose: () => void }) {
    const text = () => `${props.value > 0 ? '+' : ''}${props.value.toFixed(1).replace('.', ',')} s`;
    return (
        <div
            role="dialog"
            aria-label="Décalage des sous-titres"
            class="absolute inset-x-0 bottom-40 mx-auto flex w-[32rem] max-w-[90vw] items-center space-x-3 rounded-lg bg-panel/95 p-3 text-sm"
        >
            <button type="button" data-nav class="focusable h-12 w-12 rounded" onClick={() => props.onChange(offsetAt(props.value - OFFSET_STEP))}>
                -
            </button>
            <input
                type="range"
                data-nav
                class="focusable flex-1"
                min={-OFFSET_MAX}
                max={OFFSET_MAX}
                step={OFFSET_STEP}
                value={props.value}
                onInput={(e) => props.onChange(offsetAt(Number(e.currentTarget.value)))}
            />
            <button type="button" data-nav class="focusable h-12 w-12 rounded" onClick={() => props.onChange(offsetAt(props.value + OFFSET_STEP))}>
                +
            </button>
            <span class="w-20 text-right">{text()}</span>
            <button type="button" data-nav class="focusable h-12 rounded px-4" onClick={props.onClose}>
                Fermer
            </button>
        </div>
    );
}
