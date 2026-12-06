import { For, Show, createResource, createSignal } from 'solid-js';
import { render } from 'solid-js/web';
import { api } from '../../api';
import Icon from '../Icon';
import { Notice, message } from './A/shared';

type Entry = { Name: string; Path: string; Type: string };
type Options = { title?: string; includeFiles?: boolean; initialPath?: string };

function Browser(props: Options & { done: (path: string | null) => void }) {
    const [path, setPath] = createSignal(props.initialPath ?? '');
    const [typed, setTyped] = createSignal(props.initialPath ?? '');
    const go = (next: string) => {
        setPath(next);
        setTyped(next);
    };
    // An empty path asks for the server's default folder, then lists it.
    const [start] = createResource(
        () => (path() ? undefined : true),
        () => api<{ Path: string }>('/Environment/DefaultDirectoryBrowser').then((d) => go(d.Path)),
    );
    const [entries] = createResource(path, (p) =>
        api<Entry[]>('/Environment/DirectoryContents', { query: { path: p, includeFiles: props.includeFiles ?? false, includeDirectories: true } }),
    );
    const up = () =>
        api<string | null>('/Environment/ParentPath', { query: { path: path() } }).then(
            (p) => p && go(p),
            () => {},
        );
    const row = 'focusable flex w-full items-center space-x-3 px-3 py-2 text-left text-sm hover:bg-white/5';
    const failure = () => start.error ?? entries.error;

    return (
        <div class="anim-fade fixed inset-0 z-[70] grid place-items-center bg-black/60 p-4" onClick={() => props.done(null)} onKeyDown={(e) => e.key === 'Escape' && props.done(null)}>
            <div role="dialog" aria-modal="true" aria-label={props.title ?? 'Choisir un dossier'} class="anim-pop grid max-h-[85vh] w-full max-w-md gap-3 rounded-lg bg-panel p-5" onClick={(e) => e.stopPropagation()}>
                <h2 class="text-lg font-semibold">{props.title ?? 'Choisir un dossier'}</h2>
                <form class="flex space-x-2" onSubmit={(e) => { e.preventDefault(); setPath(typed()); }}>
                    <input class="focusable min-w-0 flex-1 rounded bg-raised px-3 py-2" data-nav aria-label="Chemin" value={typed()} onInput={(e) => setTyped(e.currentTarget.value)} />
                    <button type="submit" class="focusable rounded bg-white/5 px-3 py-2 text-sm" data-nav>Aller</button>
                </form>
                <Notice text={failure() && message(failure())} />
                <ul class="grid min-h-40 overflow-y-auto rounded bg-raised">
                    <li>
                        <button type="button" class={row} data-nav onClick={up}>
                            <Icon name="arrow_upward" size={20} />
                            <span>..</span>
                        </button>
                    </li>
                    <For each={entries()}>
                        {(e) => (
                            <li>
                                <button type="button" class={row} data-nav onClick={() => (e.Type === 'File' ? props.done(e.Path) : go(e.Path))}>
                                    <Icon name={e.Type === 'File' ? 'description' : 'folder'} size={20} />
                                    <span class="truncate">{e.Name}</span>
                                </button>
                            </li>
                        )}
                    </For>
                </ul>
                <div class="flex justify-end space-x-2">
                    <button type="button" class="focusable rounded-full bg-raised px-4 py-2 text-sm" data-nav onClick={() => props.done(null)}>Annuler</button>
                    <Show when={path()}>
                        <button type="button" class="focusable rounded-full bg-accent px-4 py-2 text-sm font-medium text-white" data-nav onClick={() => props.done(path())}>OK</button>
                    </Show>
                </div>
            </div>
        </div>
    );
}

/** Opens the server folder picker; resolves to the chosen path, or null when cancelled. */
export function pickFolder(options: Options = {}): Promise<string | null> {
    return new Promise((resolve) => {
        const el = document.createElement('div');
        document.body.append(el);
        const dispose = render(
            () => (
                <Browser
                    {...options}
                    done={(path) => {
                        dispose();
                        el.remove();
                        resolve(path);
                    }}
                />
            ),
            el,
        );
    });
}
