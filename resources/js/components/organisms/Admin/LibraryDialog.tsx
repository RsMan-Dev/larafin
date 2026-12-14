import { For, createMemo, createSignal, type JSX } from 'solid-js';
import { Libraries_addPath, Libraries_destroy, Libraries_removePath, Libraries_rename, Libraries_store } from '../../../api/apis/Libraries';
import Icon from '../../atoms/Icon';
import type { Dialog, VirtualFolder } from '../../molecules/LibraryCard';
import { t } from '../../../lib/i18n';
import { pickFolder } from './FolderBrowser';
import LibraryOptions from './LibraryOptions';
import BaseDialog from '../../molecules/Dialog';

const titles = (): Record<Dialog['kind'], string> => ({
    add: t('adminui.library.titles.add'),
    rename: t('adminui.library.titles.rename'),
    delete: t('adminui.library.titles.delete'),
    paths: t('adminui.library.titles.paths'),
    options: t('adminui.library.titles.options'),
});
const kinds = (): [string, string][] => [
    ['movies', t('adminui.library.kinds.movies')],
    ['tvshows', t('adminui.library.kinds.tvshows')],
    ['music', t('adminui.library.kinds.music')],
    ['boxsets', t('adminui.library.kinds.boxsets')],
];

type Done = (call: Promise<unknown>, reload?: boolean) => void;

/** The modal behind the library actions; each submit hands its request to the page. */
export default function LibraryDialog(props: { dialog: Dialog; folders: VirtualFolder[]; close: () => void; done: Done }) {
    const name = () => ('name' in props.dialog ? props.dialog.name : '');
    const folder = () => props.folders.find((f) => f.Name === name());
    const kind = createMemo(() => props.dialog.kind);
    const panes: Record<Dialog['kind'], () => JSX.Element> = {
        add: () => <Add done={props.done} close={props.close} />,
        rename: () => <Rename name={name()} done={props.done} close={props.close} />,
        delete: () => (
            <div class="grid gap-4">
                <p>{t('adminui.library.deleteConfirm', { name: name() })}</p>
                <button type="button" class="btn danger justify-self-start" data-nav onClick={() => {
                    props.done(Libraries_destroy({ query: { name: name() } }));
                    props.close();
                }}>
                    {t('common.delete')}
                </button>
            </div>
        ),
        options: () => <LibraryOptions folder={folder()} done={props.done} />,
        paths: () => <Paths name={name()} locations={folder()?.Locations ?? []} done={props.done} />,
    };
    return (
        <BaseDialog title={titles()[props.dialog.kind]} onClose={props.close} footer={<button type="button" data-nav onClick={props.close}>{t('common.close')}</button>}>
            {panes[kind()]()}
        </BaseDialog>
    );
}

function Add(props: { done: Done; close: () => void }) {
    const [name, setName] = createSignal('');
    const [kind, setKind] = createSignal('movies');
    const [path, setPath] = createSignal('');
    return (
        <form class="form-grid" onSubmit={(e) => {
            e.preventDefault();
            props.done(Libraries_store({ body: {}, query: { name: name(), collectionType: kind(), paths: path() } }));
            props.close();
        }}>
            <label class="grid gap-1 text-sm text-muted">
                {t('common.name')}
                <input class="w-full min-w-0" required value={name()} onInput={(e) => setName(e.currentTarget.value)} />
            </label>
            <label class="grid gap-1 text-sm text-muted">
                {t('adminui.library.contentType')}
                <select class="w-full min-w-0" onChange={(e) => setKind(e.currentTarget.value)}>
                    <For each={kinds()}>{([val, text]) => <option value={val} selected={val === kind()}>{text}</option>}</For>
                </select>
            </label>
            <label class="grid gap-1 text-sm text-muted wide">
                {t('adminui.library.folderPath')}
                <span class="flex space-x-2">
                    <input class="w-full min-w-0 flex-1" required value={path()} onInput={(e) => setPath(e.currentTarget.value)} />
                    <button type="button" data-nav onClick={() => void pickFolder({ initialPath: path() }).then((p) => p && setPath(p))}>{t('adminui.folder.browse')}</button>
                </span>
            </label>
            <button type="submit" class="wide primary justify-self-start" data-nav>{t('common.add')}</button>
        </form>
    );
}

function Rename(props: { name: string; done: Done; close: () => void }) {
    const [next, setNext] = createSignal(props.name);
    return (
        <form class="form-grid" onSubmit={(e) => {
            e.preventDefault();
            props.done(Libraries_rename({ query: { name: props.name, newName: next() } }));
            props.close();
        }}>
            <label class="grid gap-1 text-sm text-muted wide">
                {t('common.name')}
                <input class="w-full min-w-0" required value={next()} onInput={(e) => setNext(e.currentTarget.value)} />
            </label>
            <button type="submit" class="wide primary justify-self-start" data-nav>{t('adminui.library.titles.rename')}</button>
        </form>
    );
}

function Paths(props: { name: string; locations: string[]; done: Done }) {
    const [path, setPath] = createSignal('');
    return (
        <div class="form-grid">
            <ul class="wide grid gap-2 text-sm">
                <For each={props.locations}>
                    {(p) => (
                        <li class="flex items-center justify-between space-x-2">
                            <span class="truncate">{p}</span>
                            <button type="button" class="btn icon" data-nav aria-label={t('adminui.library.removePath', { path: p })} onClick={() => props.done(Libraries_removePath({ query: { name: props.name, path: p } }))}>
                                <Icon name="delete" />
                            </button>
                        </li>
                    )}
                </For>
            </ul>
            <form class="wide flex space-x-2" onSubmit={(e) => {
                e.preventDefault();
                props.done(Libraries_addPath({ body: { Name: props.name, Path: path() } }));
                setPath('');
            }}>
                <input class="w-full min-w-0 flex-1" required aria-label={t('adminui.library.newPath')} value={path()} onInput={(e) => setPath(e.currentTarget.value)} />
                <button type="button" data-nav onClick={() => void pickFolder({ initialPath: path() }).then((p) => p && setPath(p))}>{t('adminui.folder.browse')}</button>
                <button type="submit" class="primary justify-self-start" data-nav>{t('common.add')}</button>
            </form>
        </div>
    );
}
