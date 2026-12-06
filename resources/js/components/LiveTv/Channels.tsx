import { For, Show, createResource } from 'solid-js';
import { imageUrl } from '../../api';
import Icon from '../Icon';
import { channels, hour, watch } from './data';

/** The "Chaînes" tab: every channel with what it shows now; a click plays it. */
export default function Channels() {
    const [all] = createResource(channels);
    return (
        <div class="grid gap-3" style={{ 'grid-template-columns': 'repeat(auto-fill, minmax(18rem, 1fr))' }}>
            <For each={all()}>
                {(c) => (
                    <button type="button" class="focusable flex items-center space-x-3 rounded-2xl bg-raised p-3 text-left" data-nav onClick={() => void watch(c.Id)}>
                        <div class="grid h-14 w-14 shrink-0 place-items-center rounded-lg bg-white/5">
                            <Show when={imageUrl(c, 'Primary', 120)} fallback={<Icon name="live_tv" class="text-white/30" />}>
                                {(src) => <img src={src()} alt="" loading="lazy" class="max-h-full max-w-full object-contain" />}
                            </Show>
                        </div>
                        <div class="min-w-0">
                            <div class="truncate font-semibold">{[c.ChannelNumber, c.Name].filter(Boolean).join(' ')}</div>
                            <Show when={c.CurrentProgram}>
                                {(p) => (
                                    <div class="truncate text-xs text-muted">
                                        {hour(p().StartDate)} - {hour(p().EndDate)} {p().Name}
                                    </div>
                                )}
                            </Show>
                        </div>
                    </button>
                )}
            </For>
        </div>
    );
}
