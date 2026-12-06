import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import type { VirtualFolder } from '../../components/molecules/LibraryCard';
import LibraryDialog from '../../components/organisms/Admin/LibraryDialog';
import Step, { goNext, message, restoreApi } from '../../components/templates/WizardStep';

/** Media libraries: the add dialog of the administration, then the list made so far. */
export default function Library() {
    restoreApi();
    const [folders, { refetch }] = createResource(() => api<VirtualFolder[]>('/Library/VirtualFolders'));
    const [adding, setAdding] = createSignal(false);
    const [error, setError] = createSignal('');
    const done = (call: Promise<unknown>) => call.then(() => (setError(''), refetch()), (e) => setError(message(e)));
    return (
        <Step step="library" title="Bibliothèques" error={error() || (folders.error && message(folders.error))} next={() => goNext('library')}>
            <ul class="grid gap-2">
                <For each={folders() ?? []}>
                    {(f) => (
                        <li class="surface px-4 py-3">
                            <p class="font-medium">{f.Name}</p>
                            <p class="truncate text-sm text-muted">{f.Locations.join(', ')}</p>
                        </li>
                    )}
                </For>
            </ul>
            <button type="button" class="btn justify-self-start" data-nav onClick={() => setAdding(true)}>
                Ajouter une bibliothèque
            </button>
            <Show when={adding()}>
                <LibraryDialog dialog={{ kind: 'add' }} folders={folders() ?? []} close={() => setAdding(false)} done={done} />
            </Show>
        </Step>
    );
}
