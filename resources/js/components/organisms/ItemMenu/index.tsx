import { For } from 'solid-js';
import type { BaseItem } from '../../../types';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import { player } from '../../../player/controller';
import { access } from './access';
import { runCommand, type Outcome } from './actions';
import { getCommands, type Command, type MenuContext } from './commands';
import { openLayer } from './host';

export type { MenuContext } from './commands';
export type { Outcome } from './actions';

function Sheet(props: { item: BaseItem; commands: Command[]; onPick: (id?: string) => void }) {
    return (
        <Dialog label={props.item.Name} sheet onClose={() => props.onPick()}>
            <div role="menu" class="py-2">
                <For each={props.commands}>
                    {(c) => (
                        <button
                            type="button"
                            role="menuitem"
                            class={`bare focusable flex w-full items-center space-x-3 px-4 py-2 text-left text-sm hover:bg-white/10 ${c.danger ? 'text-red-400' : 'text-soft'}`}
                            data-nav
                            onClick={() => props.onPick(c.id)}
                        >
                            <Icon name={c.icon} size={20} />
                            <span>{c.name}</span>
                        </button>
                    )}
                </For>
            </div>
        </Dialog>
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
