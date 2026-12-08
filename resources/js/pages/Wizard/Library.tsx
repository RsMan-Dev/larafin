import { For, createResource, createSignal } from 'solid-js';
import { Libraries_index } from '../../api/apis/Libraries';
import LibraryDialog from '../../components/organisms/Admin/LibraryDialog';
import Step, { goNext, message, restoreApi } from '../../components/templates/WizardStep';
import { t } from '../../lib/i18n';

/** Media libraries: the add dialog of the administration, then the list made so far. */
export default function Library() {
    restoreApi();
    const [folders, { refetch }] = createResource(() => Libraries_index());
    const [adding, setAdding] = createSignal(false);
    const [error, setError] = createSignal('');
    return (
        <Step step="library" title={t('app.wizard.libraries')} error={error() || (folders.error && message(folders.error))} next={() => goNext('library')}>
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
            <button type="button" class="justify-self-start" data-nav onClick={() => setAdding(true)}>
                {t('app.wizard.addLibrary')}
            </button>
            {adding() && (
                <LibraryDialog
                    dialog={{ kind: 'add' }}
                    folders={folders() ?? []}
                    close={() => setAdding(false)}
                    done={(call) => call.then(() => (setError(''), refetch()), (e) => setError(message(e)))}
                />
            )}
        </Step>
    );
}
