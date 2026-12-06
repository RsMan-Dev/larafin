import { For, Show } from 'solid-js';
import Icon from '../Icon';

export type NavItem = { href: string; label: string; subitems?: NavItem[] };

// Sub-sections are indented under their chapter, one step per level.
function Entries(props: { items: NavItem[]; depth: number; onPick: (href: string) => void }) {
    return (
        <ul>
            <For each={props.items}>
                {(item) => (
                    <li>
                        <button
                            type="button"
                            data-nav
                            class="focusable block w-full truncate rounded-lg py-2.5 pr-3 text-left text-base hover:bg-white/10"
                            style={{ 'padding-left': `${12 + props.depth * 16}px` }}
                            onClick={() => props.onPick(item.href)}
                        >
                            {item.label}
                        </button>
                        <Show when={item.subitems?.length}>
                            <Entries items={item.subitems ?? []} depth={props.depth + 1} onPick={props.onPick} />
                        </Show>
                    </li>
                )}
            </For>
        </ul>
    );
}

export default function Toc(props: { items: NavItem[]; onPick: (href: string) => void; onClose: () => void }) {
    const pick = (href: string) => {
        props.onPick(href);
        props.onClose();
    };

    return (
        <aside class="fixed inset-y-0 left-0 z-20 flex w-80 max-w-full flex-col overflow-y-auto bg-raised text-[#e6e9ef] shadow-lg">
            <div class="flex items-center justify-between px-3 py-3">
                <p class="text-lg font-medium">Table des matières</p>
                <button
                    type="button"
                    data-nav
                    aria-label="Fermer"
                    class="focusable flex h-10 w-10 shrink-0 items-center justify-center rounded-full hover:bg-white/10"
                    onClick={props.onClose}
                >
                    <Icon name="close" />
                </button>
            </div>
            <Entries items={props.items} depth={0} onPick={pick} />
        </aside>
    );
}
