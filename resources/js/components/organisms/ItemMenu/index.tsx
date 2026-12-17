import { createEffect, createSignal, For, on, type JSX } from 'solid-js';
import type { Entry } from '../../../lib/items';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { player } from '../../../player/controller';
import { access } from './access';
import { runCommand, type Outcome } from './actions';
import { getCommands, type Command, type MenuContext } from './commands';
import { openLayer } from './host';
import { applyFilter, want } from '../../../extensions/slots';

export type { MenuContext } from './commands';
export type { Outcome } from './actions';

type Sub = 'more' | 'admin';

function Sheet(props: { item: Entry; commands: Command[]; onPick: (id?: string) => void }) {
    // The open sub-menu, or null for the main list.
    const [sub, setSub] = createSignal<Sub | null>(null);
    let menu: HTMLDivElement | undefined;
    const group = (g: NonNullable<Command['group']>) => props.commands.filter((c) => (c.group ?? 'main') === g);
    const row = (icon: string, name: string, danger: boolean | undefined, onClick: () => void) => (
        <button
            type="button"
            role="menuitem"
            class={`bare focusable flex w-full items-center space-x-3 px-4 py-2 text-left text-sm hover:bg-white/10 ${danger ? 'text-red-400' : 'text-soft'}`}
            data-nav
            onClick={onClick}
        >
            <Icon name={icon} size={20} />
            <span>{name}</span>
        </button>
    );
    const cmd = (c: Command) => row(c.icon, c.name, c.danger, () => props.onPick(c.id));
    const rows = (): JSX.Element[] => {
        const s = sub();
        if (s) return [row('arrow_back', t('common.back'), false, () => setSub(null)), ...group(s).map(cmd)];
        const subs = (['more', 'admin'] as const).flatMap((g) => {
            const cs = group(g);
            if (cs.length === 1) return [cmd(cs[0])];
            if (!cs.length) return [];
            return g === 'more'
                ? [row('more_horiz', t('item.menu.more'), false, () => setSub(g))]
                : [row('admin_panel_settings', t('item.menu.admin'), false, () => setSub(g))];
        });
        const top = group('top').map(cmd);
        const rest = [...group('main').map(cmd), ...subs];
        return [...top, ...(top.length && rest.length ? [<hr role="separator" class="my-1 border-white/10" />] : []), ...rest];
    };
    // Each list change puts the focus on its first entry (remote navigation).
    createEffect(on(sub, () => menu?.querySelector<HTMLElement>('[role="menuitem"]')?.focus(), { defer: true }));
    return (
        <Dialog label={props.item.Name} sheet onClose={() => props.onPick()}>
            <div role="menu" ref={(el) => (menu = el)}>
                <For each={rows()}>{(r) => r}</For>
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
