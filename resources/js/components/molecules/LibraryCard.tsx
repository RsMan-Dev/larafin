import { makeEventListener } from '@solid-primitives/event-listener';
import { For, createEffect, createSignal } from 'solid-js';
import { System_refreshLibraries } from '../../api/apis/System';
import Icon from '../atoms/Icon';
import { t } from '../../lib/i18n';

export type VirtualFolder = { Name: string; Locations: string[]; CollectionType: string; LibraryOptions?: Record<string, any> };
export type Dialog = { kind: 'add' } | { kind: 'rename' | 'delete' | 'paths' | 'options'; name: string };

const KINDS: Record<string, string> = { movies: 'library.card.kinds.movies', tvshows: 'library.card.kinds.tvshows', music: 'library.card.kinds.music', boxsets: 'library.card.kinds.boxsets' };

/** One virtual folder: its name, type and paths, with the actions menu. */
export default function LibraryCard(props: {
    folder: VirtualFolder;
    open: (d: Dialog) => void;
    act: (call: Promise<unknown>, reload?: boolean) => void;
}) {
    const [menu, setMenu] = createSignal(false);
    let root!: HTMLDivElement;
    // Closing listeners exist only while the menu is open.
    createEffect(() => {
        if (!menu()) return;
        makeEventListener(document, 'mousedown', (e: MouseEvent) => {
            if (!root.contains(e.target as Node)) setMenu(false);
        });
        makeEventListener(document, 'keydown', (e: KeyboardEvent) => {
            if (e.key === 'Escape') setMenu(false);
        });
    });
    return (
        <article class="grid w-72 content-between gap-3 surface p-4">
            <div class="flex items-start justify-between space-x-2">
                <div class="min-w-0">
                    <h2 class="truncate font-medium">{props.folder.Name}</h2>
                    <p class="text-sm text-muted">{t(KINDS[props.folder.CollectionType] ?? 'library.card.kinds.other')}</p>
                </div>
                <div ref={(el) => (root = el)} class="relative">
                    <button type="button" class="icon" data-nav aria-label={t('library.card.options')} aria-expanded={menu()} onClick={() => setMenu(!menu())}>
                        <Icon name="more_vert" />
                    </button>
                    {menu() && (
                        <div class="popover absolute right-0 z-10 mt-1 grid min-w-52" onClick={() => setMenu(false)}>
                            <button type="button" class="menu-item" data-nav onClick={() => props.open({ kind: 'rename', name: props.folder.Name })}>{t('library.card.rename')}</button>
                            <button type="button" class="menu-item" data-nav onClick={() => props.open({ kind: 'options', name: props.folder.Name })}>{t('library.card.manageLibrary')}</button>
                            <button type="button" class="menu-item" data-nav onClick={() => props.open({ kind: 'paths', name: props.folder.Name })}>{t('library.card.managePaths')}</button>
                            <button type="button" class="menu-item text-red-300" data-nav onClick={() => props.open({ kind: 'delete', name: props.folder.Name })}>{t('common.delete')}</button>
                        </div>
                    )}
                </div>
            </div>
            <ul class="grid gap-1 text-sm text-muted">
                <For each={props.folder.Locations}>{(p) => <li class="truncate">{p}</li>}</For>
            </ul>
            <button type="button" class="justify-self-start" data-nav onClick={() => props.act(System_refreshLibraries(), false)}>
                {t('library.card.scan')}
            </button>
        </article>
    );
}
