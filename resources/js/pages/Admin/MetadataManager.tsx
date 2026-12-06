import { For, Show, createResource, createSignal } from 'solid-js';
import { api, userId } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import { Notice, message } from '../../components/Admin/A/shared';
import { openEditor } from '../../components/Editors';
import type { EditorKind } from '../../components/Editors';
import Icon from '../../components/Icon';
import type { BaseItem } from '../../types';

const ACTIONS: [EditorKind, string][] = [
    ['metadata', 'Modifier les métadonnées'],
    ['images', 'Modifier les images'],
    ['identify', 'Identifier'],
    ['subtitles', 'Sous-titres'],
];
const children = (parentId?: string) =>
    api<{ Items: BaseItem[] }>('/Items', { query: { userId: userId(), parentId, sortBy: 'SortName', fields: 'ChildCount', enableImages: false } }).then((r) => r.Items);

/** One tree row; folders load their children on first expansion. */
function Node(props: { item: BaseItem; depth: number; pick: (item: BaseItem) => void; picked?: string }) {
    const [open, setOpen] = createSignal(false);
    const [items] = createResource(() => (open() ? props.item.Id : undefined), children);
    const folder = () => !!props.item.ChildCount || ['Series', 'Season', 'BoxSet', 'Folder', 'CollectionFolder', 'MusicAlbum', 'MusicArtist', 'Playlist'].includes(props.item.Type);
    return (
        <li>
            <div class={`flex items-center rounded ${props.picked === props.item.Id ? 'bg-white/10' : ''}`} style={{ 'padding-left': `${props.depth * 16}px` }}>
                <Show when={folder()} fallback={<span class="w-9 shrink-0" />}>
                    <button type="button" class="focusable grid h-9 w-9 shrink-0 place-items-center rounded-full text-soft" data-nav aria-expanded={open()} aria-label={open() ? 'Replier' : 'Déplier'} onClick={() => setOpen(!open())}>
                        <Icon name={open() ? 'expand_more' : 'chevron_right'} size={20} />
                    </button>
                </Show>
                <button type="button" class="focusable min-w-0 flex-1 truncate py-1.5 text-left text-sm" data-nav onClick={() => props.pick(props.item)}>
                    {props.item.Name}
                </button>
            </div>
            <Show when={open()}>
                <ul>
                    <Show when={items.error}>
                        <li class="px-2 text-sm text-red-200">{message(items.error)}</li>
                    </Show>
                    <For each={items.error ? [] : items()}>{(child) => <Node item={child} depth={props.depth + 1} pick={props.pick} picked={props.picked} />}</For>
                </ul>
            </Show>
        </li>
    );
}

/** The metadata manager: browse the libraries as a tree, edit the picked item with the item editors. */
export default function MetadataManager() {
    const [roots] = createResource(() => api<{ Items: BaseItem[] }>('/UserViews', { query: { userId: userId() } }).then((r) => r.Items));
    const [picked, setPicked] = createSignal<BaseItem>();
    const [notice, setNotice] = createSignal('');
    const edit = (kind: EditorKind) => {
        const item = picked();
        if (item) void openEditor(kind, item).then((changed) => changed && setNotice(`« ${item.Name} » modifié`));
    };

    return (
        <AdminLayout section="metadata" title="Gestionnaire de métadonnées">
            <div class="grid gap-6 md:grid-cols-2">
                <div class="grid content-start gap-2">
                    <Notice text={roots.error && message(roots.error)} />
                    <ul class="max-h-[70vh] overflow-y-auto rounded-lg bg-raised p-2">
                        <For each={roots.error ? [] : roots()}>{(item) => <Node item={item} depth={0} pick={setPicked} picked={picked()?.Id} />}</For>
                    </ul>
                </div>
                <section class="grid content-start gap-3 rounded-lg bg-raised p-4">
                    <Show when={picked()} fallback={<p class="text-muted">Choisissez un élément dans l’arbre.</p>}>
                        {(item) => (
                            <>
                                <h2 class="text-lg font-semibold">{item().Name}</h2>
                                <p class="text-sm text-muted">{item().Type}</p>
                                <div class="flex flex-wrap -ml-2 -mb-2 *:ml-2 *:mb-2">
                                    <For each={ACTIONS}>
                                        {([kind, label]) => (
                                            <button type="button" class="focusable mb-2 rounded-full bg-white/5 px-4 py-2 text-sm" data-nav onClick={() => edit(kind)}>
                                                {label}
                                            </button>
                                        )}
                                    </For>
                                </div>
                            </>
                        )}
                    </Show>
                    <Show when={notice()}>
                        <p role="status" class="text-sm text-soft">{notice()}</p>
                    </Show>
                </section>
            </div>
        </AdminLayout>
    );
}
