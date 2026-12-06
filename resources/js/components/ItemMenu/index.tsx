import { For, onCleanup, onMount } from 'solid-js';
import type { BaseItem } from '../../types';
import Icon from '../Icon';
import { player } from '../Player/controller';
import { access } from './access';
import { runCommand, type Outcome } from './actions';
import { getCommands, type Command, type MenuContext } from './commands';
import { openLayer } from './host';

export type { MenuContext } from './commands';
export type { Outcome } from './actions';

function Sheet(props: { item: BaseItem; commands: Command[]; onPick: (id?: string) => void }) {
    let root!: HTMLDivElement;
    const escape = (e: KeyboardEvent) => e.key === 'Escape' && props.onPick();
    onMount(() => {
        document.addEventListener('keydown', escape);
        root.querySelector<HTMLElement>('button')?.focus();
    });
    onCleanup(() => document.removeEventListener('keydown', escape));
    return (
        <div class="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4" onClick={() => props.onPick()}>
            <div
                ref={root}
                role="menu"
                aria-label={props.item.Name}
                class="anim-pop max-h-[85vh] w-full max-w-sm overflow-y-auto rounded-lg bg-panel py-2 shadow-xl"
                onClick={(e) => e.stopPropagation()}
            >
                <For each={props.commands}>
                    {(c) => (
                        <button
                            type="button"
                            role="menuitem"
                            class={`focusable flex w-full items-center space-x-3 px-4 py-2 text-left text-sm hover:bg-white/10 ${c.danger ? 'text-red-400' : 'text-soft'}`}
                            data-nav
                            onClick={() => props.onPick(c.id)}
                        >
                            <Icon name={c.icon} size={20} />
                            <span>{c.name}</span>
                        </button>
                    )}
                </For>
            </div>
        </div>
    );
}

/** The one item context menu (cards, item page, lists): resolves once the chosen command has finished. */
export async function openItemMenu(item: BaseItem, ctx: MenuContext = {}): Promise<Outcome> {
    const rights = await access();
    const commands = getCommands(item, rights, { playerActive: !!player.state.itemId, canQueue: !!player.state.itemId, ...ctx });
    if (!commands.length) return 'none';
    const id = await openLayer<string | undefined>((done) => <Sheet item={item} commands={commands} onPick={done} />);
    return id ? runCommand(id, item, ctx) : 'none';
}
