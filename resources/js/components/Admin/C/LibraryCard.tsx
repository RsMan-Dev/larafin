import { For, Show, createSignal } from 'solid-js';
import { api } from '../../../api';
import Icon from '../../Icon';

export type VirtualFolder = { Name: string; Locations: string[]; CollectionType: string; LibraryOptions?: Record<string, any> };
export type Dialog = { kind: 'add' } | { kind: 'rename' | 'delete' | 'paths' | 'options'; name: string };

const KINDS: Record<string, string> = { movies: 'Films', tvshows: 'Séries', music: 'Musique', boxsets: 'Collections' };
const entry = 'focusable block w-full px-4 py-2 text-left text-sm hover:bg-white/5';

/** One virtual folder: its name, type and paths, with the actions menu. */
export default function LibraryCard(props: {
    folder: VirtualFolder;
    open: (d: Dialog) => void;
    act: (call: Promise<unknown>, reload?: boolean) => void;
}) {
    const [menu, setMenu] = createSignal(false);
    const pick = (d: Dialog) => props.open(d);
    return (
        <article class="grid w-72 content-between gap-3 rounded-lg bg-raised p-4">
            <div class="flex items-start justify-between space-x-2">
                <div class="min-w-0">
                    <h2 class="truncate font-medium">{props.folder.Name}</h2>
                    <p class="text-sm text-muted">{KINDS[props.folder.CollectionType] ?? 'Autre'}</p>
                </div>
                <div class="relative">
                    <button type="button" class="focusable grid h-9 w-9 place-items-center rounded-full text-soft hover:bg-white/10" data-nav aria-label="Options" aria-expanded={menu()} onClick={() => setMenu(!menu())}>
                        <Icon name="more_vert" />
                    </button>
                    <Show when={menu()}>
                        <div class="absolute right-0 z-10 mt-1 grid min-w-52 rounded bg-panel py-1 shadow-lg" onClick={() => setMenu(false)}>
                            <button type="button" class={entry} data-nav onClick={() => pick({ kind: 'rename', name: props.folder.Name })}>Renommer</button>
                            <button type="button" class={entry} data-nav onClick={() => pick({ kind: 'options', name: props.folder.Name })}>Gérer la bibliothèque</button>
                            <button type="button" class={entry} data-nav onClick={() => pick({ kind: 'paths', name: props.folder.Name })}>Gérer les dossiers</button>
                            <button type="button" class={`${entry} text-red-300`} data-nav onClick={() => pick({ kind: 'delete', name: props.folder.Name })}>Supprimer</button>
                        </div>
                    </Show>
                </div>
            </div>
            <ul class="grid gap-1 text-sm text-muted">
                <For each={props.folder.Locations}>{(p) => <li class="truncate">{p}</li>}</For>
            </ul>
            <button type="button" class="focusable justify-self-start rounded bg-white/5 px-4 py-2 text-sm text-soft" data-nav onClick={() => props.act(api('/Library/Refresh', { method: 'POST' }), false)}>
                Analyser
            </button>
        </article>
    );
}
