import { For, Show, createResource } from 'solid-js';
import { imageUrl } from '../../../lib/items';
import Icon from '../../atoms/Icon';
import { channels, hour, watch } from './data';

/** The "Chaînes" tab: every channel with what it shows now; a click plays it. */
export default function Channels() {
    const [all] = createResource(channels);
    return (
        <div class="grid gap-3" style={{ 'grid-template-columns': 'repeat(auto-fill, minmax(18rem, 1fr))' }}>
            <For each={all()}>
                {(c) => (
                    <button type="button" class="bare focusable surface flex items-center space-x-3 p-3 text-left" data-nav onClick={() => void watch(c.Id)}>
                        <span class="grid h-14 w-14 shrink-0 place-items-center rounded-lg bg-white/5">
                            <Show when={imageUrl(c, 'Primary', 120)} fallback={<Icon name="live_tv" class="text-white/30" />}>
                                {(src) => <img src={src()} alt="" loading="lazy" class="max-h-full max-w-full object-contain" />}
                            </Show>
                        </span>
                        <span class="min-w-0">
                            <span class="block truncate font-semibold">{[c.ChannelNumber, c.Name].filter(Boolean).join(' ')}</span>
                            <Show when={c.CurrentProgram}>
                                {(p) => (
                                    <span class="block truncate text-xs text-muted">
                                        {hour(p().StartDate)} - {hour(p().EndDate)} {p().Name}
                                    </span>
                                )}
                            </Show>
                        </span>
                    </button>
                )}
            </For>
        </div>
    );
}
