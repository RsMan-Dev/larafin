import { For } from 'solid-js';
import type { Entry } from '../../../lib/items';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import { player } from '../../../player/controller';
import { access } from './access';
import { runCommand, type Outcome } from './actions';
import { getCommands, type Command, type MenuContext } from './commands';
import { openLayer } from './host';
import { applyFilter, want } from '../../../extensions/slots';

export type { MenuContext } from './commands';
export type { Outcome } from './actions';

function Sheet(props: { item: Entry; commands: Command[]; onPick: (id?: string) => void }) {
    return (
        <Dialog label={props.item.Name} sheet onClose={() => props.onPick()}>
            <div role="menu">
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
export async function openItemMenu(item: Entry, ctx: MenuContext = {}): Promise<Outcome> {
    // The extensions filtering this menu start on its first opening: their filters are in place before it reads them.
    const [rights] = await Promise.all([access(), want('item.menu')]);
    const commands = applyFilter('item.menu', getCommands(item, rights, { playerActive: !!player.state.itemId, canQueue: !!player.state.itemId, ...ctx }), { item, ctx });
    if (!commands.length) return 'none';
    const id = await openLayer<string | undefined>((done) => <Sheet item={item} commands={commands} onPick={done} />);
    const own = commands.find((c) => c.id === id)?.run;
    if (own) return (await own()) || 'none';
    return id ? runCommand(id, item, ctx) : 'none';
}
