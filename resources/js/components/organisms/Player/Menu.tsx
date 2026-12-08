import { For, onCleanup, onMount } from 'solid-js';
import Icon from '../../atoms/Icon';
import { isTv } from '../../../hooks/appearance';

// The control that opened the first menu of a chain (settings, then a submenu): the focus goes back to it.
let opener: HTMLElement | null = null;

export type MenuItem = { label: string; active?: boolean; onPick?: () => void };

/** Popover above its anchor; items without onPick are read-only. */
export default function Menu(props: { title: string; items: MenuItem[] }) {
    let box!: HTMLDivElement;
    const active = document.activeElement as HTMLElement | null;
    if (!active?.closest('[role=menu]')) opener = active;
    // A remote lands on the picked item, as Netflix; once the menu closes, back on its opener.
    onMount(() => isTv() && (box.querySelector<HTMLElement>('[data-active]') ?? box.querySelector<HTMLElement>('[role=menuitem]'))?.focus());
    onCleanup(() =>
        queueMicrotask(() => {
            const now = document.activeElement;
            if ((!now || now === document.body) && opener?.isConnected) opener.focus();
        }),
    );
    return (
        <div ref={box} role="menu" class="popover absolute right-0 bottom-full mb-2 min-w-56">
            <p class="label px-4 pt-4">{props.title}</p>
            <For each={props.items}>
                {(item) =>
                    item.onPick ? (
                        <button
                            type="button"
                            role="menuitem"
                            data-nav
                            data-active={item.active ? '' : undefined}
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
