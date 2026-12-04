import { For } from 'solid-js';
import Icon from '../Icon';

export type MenuItem = { label: string; active?: boolean; onPick?: () => void };

/** Popover above its anchor; items without onPick are read-only. */
export default function Menu(props: { title: string; note?: string; items: MenuItem[] }) {
    return (
        <div role="menu" class="absolute right-0 bottom-full mb-2 min-w-56 rounded-lg bg-panel/95 p-2 text-sm shadow-xl">
            <p class="px-3 py-2 font-medium">{props.title}</p>
            {props.note && <p class="px-3 pb-2 text-xs text-muted">{props.note}</p>}
            <For each={props.items}>
                {(item) =>
                    item.onPick ? (
                        <button
                            type="button"
                            role="menuitem"
                            data-nav
                            class="focusable flex h-12 w-full items-center rounded px-3 text-left hover:bg-white/10"
                            onClick={item.onPick}
                        >
                            <Icon name={item.active ? 'check' : 'blank'} class="mr-2" />
                            {item.label}
                        </button>
                    ) : (
                        <p class="flex h-12 items-center px-3 text-soft">{item.label}</p>
                    )
                }
            </For>
        </div>
    );
}
