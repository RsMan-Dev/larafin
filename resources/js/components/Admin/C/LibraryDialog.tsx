import { For, Match, Switch, createSignal } from 'solid-js';
import { api } from '../../../api';
import Icon from '../../Icon';
import type { Dialog, VirtualFolder } from './LibraryCard';
import { pickFolder } from '../FolderBrowser';
import LibraryOptions from '../D/LibraryOptions';
import BaseDialog from '../../Dialog';

const input = 'rounded bg-raised px-3 py-2 outline-none focus:outline-2 focus:outline-accent';
const button = 'focusable justify-self-start rounded bg-accent px-4 py-2 font-medium text-accent-on';
const TITLES: Record<Dialog['kind'], string> = {
    add: 'Ajouter une bibliothèque',
    rename: 'Renommer',
    delete: 'Supprimer la bibliothèque',
    paths: 'Gérer les dossiers',
    options: 'Options de la bibliothèque',
};
const KINDS: [string, string][] = [['movies', 'Films'], ['tvshows', 'Séries'], ['music', 'Musique'], ['boxsets', 'Collections']];

type Done = (call: Promise<unknown>, reload?: boolean) => void;

/** The modal behind the library actions; each submit hands its request to the page. */
export default function LibraryDialog(props: { dialog: Dialog; folders: VirtualFolder[]; close: () => void; done: Done }) {
    const name = () => ('name' in props.dialog ? props.dialog.name : '');
    const folder = () => props.folders.find((f) => f.Name === name());
    return (
        <BaseDialog title={TITLES[props.dialog.kind]} onClose={props.close} footer={<button type="button" class="btn" data-nav onClick={props.close}>Fermer</button>}>
            <Switch>
                <Match when={props.dialog.kind === 'add'}>
                    <Add done={props.done} close={props.close} />
                </Match>
                <Match when={props.dialog.kind === 'rename'}>
                    <Rename name={name()} done={props.done} close={props.close} />
                </Match>
                <Match when={props.dialog.kind === 'delete'}>
                    <div class="grid gap-4">
                        <p>Supprimer la bibliothèque « {name()} » ?</p>
                        <button type="button" class="focusable justify-self-start rounded bg-red-700 px-4 py-2 font-medium text-white" data-nav onClick={() => {
                            props.done(api('/Library/VirtualFolders', { method: 'DELETE', query: { name: name() } }));
                            props.close();
                        }}>
                            Supprimer
                        </button>
                    </div>
                </Match>
                <Match when={props.dialog.kind === 'options'}>
                    <LibraryOptions folder={folder()} done={props.done} />
                </Match>
                <Match when={props.dialog.kind === 'paths'}>
                    <Paths name={name()} locations={folder()?.Locations ?? []} done={props.done} />
                </Match>
            </Switch>
        </BaseDialog>
    );
}

function Add(props: { done: Done; close: () => void }) {
    const [name, setName] = createSignal('');
    const [kind, setKind] = createSignal('movies');
    const [path, setPath] = createSignal('');
    const submit = (e: SubmitEvent) => {
        e.preventDefault();
        props.done(api('/Library/VirtualFolders', { method: 'POST', query: { name: name(), collectionType: kind(), paths: path() } }));
        props.close();
    };
    return (
        <form class="grid gap-4" onSubmit={submit}>
            <label class="grid gap-1 text-sm text-muted">
                Nom
                <input class={input} required value={name()} onInput={(e) => setName(e.currentTarget.value)} />
            </label>
            <label class="grid gap-1 text-sm text-muted">
                Type de contenu
                <select class={input} onChange={(e) => setKind(e.currentTarget.value)}>
                    <For each={KINDS}>{([val, text]) => <option value={val} selected={val === kind()}>{text}</option>}</For>
                </select>
            </label>
            <label class="grid gap-1 text-sm text-muted">
                Chemin du dossier
                <span class="flex space-x-2">
                    <input class={`${input} min-w-0 flex-1`} required value={path()} onInput={(e) => setPath(e.currentTarget.value)} />
                    <button type="button" class="focusable rounded bg-white/5 px-3 py-2 text-soft" data-nav onClick={() => void pickFolder({ initialPath: path() }).then((p) => p && setPath(p))}>Parcourir</button>
                </span>
            </label>
            <button type="submit" class={button} data-nav>Ajouter</button>
        </form>
    );
}

function Rename(props: { name: string; done: Done; close: () => void }) {
    const [next, setNext] = createSignal(props.name);
    const submit = (e: SubmitEvent) => {
        e.preventDefault();
        props.done(api('/Library/VirtualFolders/Name', { method: 'POST', query: { name: props.name, newName: next() } }));
        props.close();
    };
    return (
        <form class="grid gap-4" onSubmit={submit}>
            <label class="grid gap-1 text-sm text-muted">
                Nom
                <input class={input} required value={next()} onInput={(e) => setNext(e.currentTarget.value)} />
            </label>
            <button type="submit" class={button} data-nav>Renommer</button>
        </form>
    );
}

function Paths(props: { name: string; locations: string[]; done: Done }) {
    const [path, setPath] = createSignal('');
    const add = (e: SubmitEvent) => {
        e.preventDefault();
        props.done(api('/Library/VirtualFolders/Paths', { method: 'POST', body: { Name: props.name, Path: path() } }));
        setPath('');
    };
    return (
        <div class="grid gap-4">
            <ul class="grid gap-2 text-sm">
                <For each={props.locations}>
                    {(p) => (
                        <li class="flex items-center justify-between space-x-2">
                            <span class="truncate">{p}</span>
                            <button type="button" class="focusable grid h-9 w-9 shrink-0 place-items-center rounded-full text-soft hover:bg-white/10" data-nav aria-label={`Retirer ${p}`} onClick={() => props.done(api('/Library/VirtualFolders/Paths', { method: 'DELETE', query: { name: props.name, path: p } }))}>
                                <Icon name="delete" />
                            </button>
                        </li>
                    )}
                </For>
            </ul>
            <form class="flex space-x-2" onSubmit={add}>
                <input class={`${input} min-w-0 flex-1`} required aria-label="Nouveau chemin" value={path()} onInput={(e) => setPath(e.currentTarget.value)} />
                <button type="button" class="focusable rounded bg-white/5 px-3 py-2 text-soft" data-nav onClick={() => void pickFolder({ initialPath: path() }).then((p) => p && setPath(p))}>Parcourir</button>
                <button type="submit" class={button} data-nav>Ajouter</button>
            </form>
        </div>
    );
}
