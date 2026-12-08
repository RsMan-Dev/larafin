import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
import { Items_index, Items_userViews } from '../../api/apis/Items';
import AdminLayout from '../../components/templates/AdminLayout';
import { message } from '../../lib/errors';
import Alert from '../../components/atoms/Alert';
import { openEditor } from '../../components/organisms/Editors';
import type { EditorKind } from '../../components/organisms/Editors';
import Icon from '../../components/atoms/Icon';
import type { Entry } from '../../lib/items';

const ACTIONS: [EditorKind, string][] = [
    ['metadata', 'admin.metadataManager.editMetadata'],
    ['images', 'admin.metadataManager.editImages'],
    ['identify', 'admin.metadataManager.identify'],
    ['subtitles', 'admin.metadataManager.subtitles'],
];
const children = (parentId?: string) =>
    Items_index({ query: { parentId, sortBy: 'SortName', fields: 'ChildCount', enableImages: false } }).then((r) => r.Items);

/** One tree row; folders load their children on first expansion. */
function Node(props: { item: Entry; depth: number; pick: (item: Entry) => void; picked?: string }) {
    const [open, setOpen] = createSignal(false);
    const [items] = createResource(() => (open() ? props.item.Id : undefined), children);
    return (
        <li>
            <div class="flex items-center" style={{ 'padding-left': `${props.depth * 16}px` }}>
                <Show when={!!props.item.ChildCount || ['Series', 'Season', 'BoxSet', 'Folder', 'CollectionFolder', 'MusicAlbum', 'MusicArtist', 'Playlist'].includes(props.item.Type)} fallback={<span class="w-9 shrink-0" />}>
                    <button type="button" class="icon" data-nav aria-expanded={open()} aria-label={open() ? t('admin.metadataManager.collapse') : t('admin.metadataManager.expand')} onClick={() => setOpen(!open())}>
                        <Icon name={open() ? 'expand_more' : 'chevron_right'} size={20} />
                    </button>
                </Show>
                <button type="button" class="nav-link min-w-0 flex-1 truncate text-left" data-nav aria-pressed={props.picked === props.item.Id} onClick={() => props.pick(props.item)}>
                    {props.item.Name}
                </button>
            </div>
            {open() && (
                <ul>
                    <Show when={items.error}>
                        <li class="px-2 text-sm text-red-200">{message(items.error)}</li>
                    </Show>
                    <For each={items.error ? [] : items()}>{(child) => <Node item={child} depth={props.depth + 1} pick={props.pick} picked={props.picked} />}</For>
                </ul>
            )}
        </li>
    );
}

/** The metadata manager: browse the libraries as a tree, edit the picked item with the item editors. */
export default function MetadataManager() {
    const [roots] = createResource(() => Items_userViews().then((r) => r.Items));
    const [picked, setPicked] = createSignal<Entry>();
    const [notice, setNotice] = createSignal('');
    const edit = (kind: EditorKind) => {
        const item = picked();
        if (item) void openEditor(kind, item).then((changed) => changed && setNotice(t('admin.metadataManager.changed', { name: String(item.Name) })));
    };

    return (
        <AdminLayout section="metadata" title={t('admin.metadataManager.title')}>
            <div class="grid gap-6 md:grid-cols-2">
                <div class="grid content-start gap-2">
                    <Alert text={roots.error && message(roots.error)} />
                    <ul class="surface max-h-[70vh] overflow-y-auto p-2">
                        <For each={roots.error ? [] : roots()}>{(item) => <Node item={item} depth={0} pick={setPicked} picked={picked()?.Id} />}</For>
                    </ul>
                </div>
                <section class="grid content-start gap-3 surface p-4">
                    <Show when={picked()} fallback={<p class="text-muted">{t('admin.metadataManager.pickItem')}</p>}>
                        {(item) => (
                            <>
                                <h2 class="text-lg font-semibold">{item().Name}</h2>
                                <p class="text-sm text-muted">{item().Type}</p>
                                <div class="wrap">
                                    <For each={ACTIONS}>
                                        {([kind, label]) => (
                                            <button type="button" class="mb-2" data-nav onClick={() => edit(kind)}>
                                                {t(label)}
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
