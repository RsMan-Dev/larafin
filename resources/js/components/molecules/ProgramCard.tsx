import { Show, createSignal, lazy } from 'solid-js';
import { imageUrl } from '../../lib/items';
import Icon from '../atoms/Icon';
const ProgramDialog = lazy(() => import('../organisms/LiveTv/ProgramDialog'));
import { span, timerOf } from '../organisms/LiveTv/data';
import type { Program } from '../organisms/LiveTv/data';

/** A programme as a backdrop card; a click opens its details. */
export default function ProgramCard(props: { program: Program }) {
    const [open, setOpen] = createSignal(false);
    const p = () => props.program;
    const image = () => imageUrl(p(), 'Primary', 640);

    return (
        <div class="relative shrink-0" style={{ width: 'var(--card-backdrop)' }}>
            <button type="button" class="bare focusable absolute inset-0 z-10 rounded-2xl" data-nav aria-label={p().Name} onPointerEnter={() => ProgramDialog.preload()} onFocus={() => ProgramDialog.preload()} onClick={() => setOpen(true)} />
            <div class="surface relative overflow-hidden" style={{ 'aspect-ratio': '16 / 9' }}>
                <Show when={image()} fallback={<Icon name="live_tv" size={48} class="absolute inset-0 grid place-items-center text-white/25" />}>
                    {(src) => <img src={src()} alt="" loading="lazy" class="h-full w-full object-cover" />}
                </Show>
                <Show when={timerOf(p())}>
                    <Icon name="fiber_manual_record" size={20} class="absolute top-2 right-2 text-red-500" />
                </Show>
            </div>
            <p class="mt-1 truncate text-sm">{p().Name}</p>
            <p class="truncate text-xs text-muted">{p().EpisodeTitle ?? span(p().StartDate, p().EndDate)}</p>
            <Show when={open()}>
                <ProgramDialog program={p()} onClose={() => setOpen(false)} />
            </Show>
        </div>
    );
}
