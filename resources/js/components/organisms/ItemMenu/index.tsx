import { createEffect, createSignal, For, on, type JSX } from 'solid-js';
import type { Entry } from '../../../lib/items';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { player } from '../../../player/controller';
import { access } from './access';
import { runCommand, type Outcome } from './actions';
import { ADMIN, canPlaylist, getCommands, type Command, type MenuContext } from './commands';
import { openLayer } from './host';
import { watchLaterId } from './AddTo';
import { Playlists_ofItem } from '../../../api/apis/Playlists';
import { applyFilter, want } from '../../../extensions/slots';

export type { MenuContext } from './commands';
export type { Outcome } from './actions';

type Sub = 'more' | 'remove';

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
    const hr = () => <hr role="separator" class="my-1 border-white/10" />;
    // The "more" admin commands come after the others, past a separator.
    const entries = (g: Sub): JSX.Element[] => {
        const cs = group(g);
        if (g === 'remove') return cs.map(cmd);
        const plain = cs.filter((c) => !ADMIN.includes(c.id));
        const admin = cs.filter((c) => ADMIN.includes(c.id));
        return [...plain.map(cmd), ...(plain.length && admin.length ? [hr()] : []), ...admin.map(cmd)];
    };
    // One command shows as is; more open their sub-menu.
    const opener = (g: Sub, icon: string, label: string): JSX.Element[] => {
        const cs = group(g);
        if (cs.length === 1) return [cmd(cs[0])];
        return cs.length ? [row(icon, label, false, () => setSub(g))] : [];
    };
    const rows = (): JSX.Element[] => {
        const s = sub();
        if (s) return [row('arrow_back', t('common.back'), false, () => setSub(null)), ...entries(s)];
        const top = group('top').map(cmd);
        const removes = opener('remove', 'playlist_remove', t('item.menu.removeFromPlaylists'));
        const rest = [...group('main').map(cmd), ...opener('more', 'more_horiz', t('item.menu.more'))];
        return [...top, ...(top.length && (removes.length || rest.length) ? [hr()] : []), ...removes, ...rest];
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

/** The playlists holding the item, one entry per playlist with its entry ids; none when it cannot go in one or the lookup fails. */
async function memberships(item: Entry): Promise<NonNullable<MenuContext['memberOf']>> {
    if (!canPlaylist(item)) return [];
    const entries = await Playlists_ofItem({ path: { itemId: item.Id } }).then((r) => r.Items, () => []);
    const lists = new Map<string, { Id: string; Name: string; entryIds: string[] }>();
    for (const e of entries) {
        const list = lists.get(e.Id) ?? { Id: e.Id, Name: e.Name ?? '', entryIds: [] };
        list.entryIds.push(e.PlaylistItemId);
        lists.set(e.Id, list);
    }
    return [...lists.values()];
}

/** The one item context menu (cards, item page, lists): resolves once the chosen command has finished. */
export async function openItemMenu(item: Entry, ctx: MenuContext = {}): Promise<Outcome> {
    // The extensions filtering this menu start on its first opening: their filters are in place before it reads them.
    const [rights, memberOf, watchLater] = await Promise.all([access(), memberships(item), watchLaterId(), want('item.menu')]);
    const full: MenuContext = { ...ctx, memberOf, watchLaterId: watchLater };
    const commands = applyFilter('item.menu', getCommands(item, rights, { playerActive: !!player.state.itemId, canQueue: !!player.state.itemId, ...full }), { item, ctx: full });
    if (!commands.length) return 'none';
    const id = await openLayer<string | undefined>((done) => <Sheet item={item} commands={commands} onPick={done} />);
    const own = commands.find((c) => c.id === id)?.run;
    if (own) return (await own()) || 'none';
    return id ? runCommand(id, item, full) : 'none';
}
