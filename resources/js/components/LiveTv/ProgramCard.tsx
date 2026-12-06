import { Show, createSignal } from 'solid-js';
import { imageUrl } from '../../api';
import Icon from '../Icon';
import ProgramDialog from './ProgramDialog';
import { span, timerOf } from './data';
import type { Program } from './data';

/** A programme as a backdrop card; a click opens its details. */
export default function ProgramCard(props: { program: Program }) {
    const [open, setOpen] = createSignal(false);
    const p = () => props.program;
    const image = () => imageUrl(p(), 'Primary', 640);

    return (
        <div class="relative shrink-0" style={{ width: 'var(--card-backdrop)' }}>
            <button type="button" class="focusable absolute inset-0 z-10 rounded-2xl" data-nav aria-label={p().Name} onClick={() => setOpen(true)} />
            <div class="relative overflow-hidden rounded-2xl border border-edge bg-raised" style={{ 'aspect-ratio': '16 / 9' }}>
                <Show when={image()} fallback={<Icon name="live_tv" size={48} class="absolute inset-0 grid place-items-center text-white/25" />}>
                    {(src) => <img src={src()} alt="" loading="lazy" class="h-full w-full object-cover" />}
                </Show>
                <Show when={timerOf(p())}>
                    <Icon name="fiber_manual_record" size={20} class="absolute top-2 right-2 text-red-500" />
                </Show>
            </div>
            <div class="mt-1 truncate text-sm">{p().Name}</div>
            <div class="truncate text-xs text-muted">{p().EpisodeTitle ?? span(p().StartDate, p().EndDate)}</div>
            <Show when={open()}>
                <ProgramDialog program={p()} onClose={() => setOpen(false)} />
            </Show>
        </div>
    );
}
