import { For, Show } from 'solid-js';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { PROTOCOL_UI, type ProtocolRoute } from '../../../player/protocols';

/** One button per protocol (player/protocols.ts), shown while its target is available; lit while playback goes there. */
export default function RouteButtons(props: { routes: ProtocolRoute[]; class: string }) {
    return (
        <For each={props.routes}>
            {(route) => {
                const ui = PROTOCOL_UI[route.id];
                const label = () => t(ui.label);
                return (
                    <Show when={route.available() || route.connected()}>
                        <button
                            type="button"
                            data-nav
                            aria-label={label()}
                            title={label()}
                            aria-pressed={route.connected()}
                            class={`${props.class} ${route.connected() ? 'text-accent' : ''}`}
                            onClick={() => (route.connected() ? route.disconnect() : void route.connect())}
                        >
                            <Icon name={ui.icon} />
                        </button>
                    </Show>
                );
            }}
        </For>
    );
}
