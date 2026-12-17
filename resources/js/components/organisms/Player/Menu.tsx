import { For, onCleanup, onMount } from 'solid-js';
import Icon from '../../atoms/Icon';
import { isTv } from '../../../hooks/appearance';

// The control that opened the first menu of a chain (settings, then a submenu): the focus goes back to it.
let opener: HTMLElement | null = null;
// The item picked last, by its menu's title: back from a submenu lands on the item that opened it.
let picked: { title: string; index: number } | null = null;

/** A panel a menu opened (stats, subtitle sync) gives the focus back to that menu's opener as it closes. */
export const focusOpener = () => void (opener?.isConnected && opener.focus());

export type MenuItem = { label: string; active?: boolean; onPick?: () => void; preload?: () => void };

/** Popover above its anchor; items without onPick are read-only. */
export default function Menu(props: { title: string; items: MenuItem[] }) {
    let box!: HTMLDivElement;
    const active = document.activeElement as HTMLElement | null;
    const chained = !!active?.closest('[role=menu]');
    if (!chained) opener = active;
    const items = () => box.querySelectorAll<HTMLElement>('[role=menuitemradio]');
    // A remote lands on the picked item, as Netflix; once the menu closes, back on its opener.
    onMount(() => isTv() && ((chained && picked?.title === props.title && items()[picked.index]) || box.querySelector<HTMLElement>('[data-active]') || items()[0])?.focus());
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
                            role="menuitemradio"
                            aria-checked={!!item.active}
                            data-nav
                            data-active={item.active ? '' : undefined}
                            class="menu-item"
                            onPointerEnter={() => item.preload?.()}
                            onFocus={() => item.preload?.()}
                            onClick={(e) => {
                                picked = { title: props.title, index: [...items()].indexOf(e.currentTarget) };
                                item.onPick!();
                            }}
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
