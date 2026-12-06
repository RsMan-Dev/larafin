import { For } from 'solid-js';
import Icon from '../../atoms/Icon';

export type MenuItem = { label: string; active?: boolean; onPick?: () => void };

/** Popover above its anchor; items without onPick are read-only. */
export default function Menu(props: { title: string; items: MenuItem[] }) {
    return (
        <div role="menu" class="popover absolute right-0 bottom-full mb-2 min-w-56">
            <p class="label px-4 pt-4">{props.title}</p>
            <For each={props.items}>
                {(item) =>
                    item.onPick ? (
                        <button
                            type="button"
                            role="menuitem"
                            data-nav
                            class="menu-item"
                            onClick={item.onPick}
                        >
                            <Icon name="check" class={`mr-2 ${item.active ? '' : 'invisible'}`} />
                            {item.label}
                        </button>
                    ) : (
                        <p class="flex h-12 items-center px-4 text-soft">{item.label}</p>
                    )
                }
            </For>
        </div>
    );
}
