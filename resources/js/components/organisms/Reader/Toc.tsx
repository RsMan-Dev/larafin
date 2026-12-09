import { makeEventListener } from '@solid-primitives/event-listener';
import { For, onMount } from 'solid-js';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';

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
                            class="menu-item"
                            style={{ 'padding-left': `${12 + props.depth * 16}px` }}
                            onClick={() => props.onPick(item.href)}
                        >
                            {item.label}
                        </button>
                        {!!item.subitems?.length && <Entries items={item.subitems ?? []} depth={props.depth + 1} onPick={props.onPick} />}
                    </li>
                )}
            </For>
        </ul>
    );
}

export default function Toc(props: { items: NavItem[]; onPick: (href: string) => void; onClose: () => void }) {
    let el!: HTMLElement;
    onMount(() => {
        (el.querySelector<HTMLElement>('ul [data-nav]') ?? el.querySelector<HTMLElement>('[data-nav]'))?.focus();
        // Caught before the reader's own Escape, which would close the book.
        makeEventListener(
            window,
            'keydown',
            (e: KeyboardEvent) => {
                if (e.key !== 'Escape') return;
                e.preventDefault();
                e.stopImmediatePropagation();
                props.onClose();
            },
            { capture: true },
        );
    });
    return (
        <aside ref={(e) => (el = e)} class="fixed inset-y-0 left-0 z-20 flex w-80 max-w-full flex-col overflow-y-auto bg-raised text-[#e6e9ef] shadow-lg">
            <header class="flex items-center justify-between px-3 py-3">
                <h2 class="text-lg font-medium">{t('library.reader.toc')}</h2>
                <button
                    type="button"
                    data-nav
                    aria-label={t('common.close')}
                    class="icon"
                    onClick={props.onClose}
                >
                    <Icon name="close" />
                </button>
            </header>
            <Entries
                items={props.items}
                depth={0}
                onPick={(href) => {
                    props.onPick(href);
                    props.onClose();
                }}
            />
        </aside>
    );
}
