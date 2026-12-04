import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../api';
import AdminLayout from '../../components/Admin/AdminLayout';
import ConfigForm, { type Field, type Obj, loaded } from '../../components/Admin/C/ConfigForm';
import LibraryCard, { type Dialog, type VirtualFolder } from '../../components/Admin/C/LibraryCard';
import LibraryDialog from '../../components/Admin/C/LibraryDialog';
import { locales } from '../../components/Admin/C/locales';
import SubTabs from '../../components/Admin/C/SubTabs';

type Tab = 'folders' | 'display' | 'metadata' | 'nfo';
const TABS: [Tab, string][] = [
    ['folders', 'Médiathèques'],
    ['display', 'Affichage'],
    ['metadata', 'Métadonnées'],
    ['nfo', 'NFO'],
];
const DISPLAY: Field[] = [
    { key: 'EnableFolderView', label: 'Afficher une vue par dossiers pour montrer les dossiers multimédias en intégralité', kind: 'bool' },
    { key: 'DisplaySpecialsWithinSeasons', label: 'Afficher les épisodes spéciaux avec leur saison de diffusion', kind: 'bool' },
    { key: 'EnableGroupingMoviesIntoCollections', label: 'Grouper les films en collections', kind: 'bool' },
    { key: 'EnableGroupingShowsIntoCollections', label: 'Grouper les séries dans les collections', kind: 'bool' },
    { key: 'EnableExternalContentInSuggestions', label: 'Activer le contenu externe dans les suggestions', kind: 'bool' },
];
const CHAPTERS: Field[] = [
    { key: 'DummyChapterDuration', label: 'Intervalle entre deux chapitres factices en secondes (0 = désactivé)', kind: 'number' },
    { key: 'ChapterImageResolution', label: 'Résolution des chapitres factices', kind: 'text' },
];

/** Libraries: the virtual folders, then the display, metadata and NFO settings of the server. */
export default function Libraries() {
    const [tab, setTab] = createSignal<Tab>('folders');
    const [folders, { refetch }] = createResource(() => api<VirtualFolder[]>('/Library/VirtualFolders'));
    const [system, { mutate }] = createResource(() => api<Obj>('/System/Configuration'));
    const locale = locales(() => tab() === 'metadata');
    const [dialog, setDialog] = createSignal<Dialog>();
    const [error, setError] = createSignal('');
    const list = () => loaded(folders) ?? [];

    const act = (call: Promise<unknown>, reload = true) =>
        call.then(
            () => {
                setError('');
                if (reload) refetch();
            },
            (e) => setError(`Erreur : ${e}`),
        );
    const metadata = (): Field[] => [
        { key: 'PreferredMetadataLanguage', label: 'Langue de métadonnées préférée', kind: 'select', options: locale.language() },
        { key: 'MetadataCountryCode', label: 'Pays/Région', kind: 'select', options: locale.country() },
        ...CHAPTERS,
    ];

    return (
        <AdminLayout section="libraries" title="Bibliothèques">
            <div class="grid gap-6">
                <SubTabs tabs={TABS} current={tab()} pick={setTab} />
                <Show when={error() || folders.error}>
                    <p role="alert" class="rounded bg-red-950/60 px-3 py-2 text-sm text-red-200">{error() || `Erreur : ${folders.error}`}</p>
                </Show>
                <Show when={tab() === 'folders'}>
                    <div class="grid gap-4">
                        <div class="flex flex-wrap -ml-2 -mb-2 *:ml-2 *:mb-2">
                            <button type="button" class="focusable mb-2 rounded bg-accent px-4 py-2 font-medium text-white" data-nav onClick={() => setDialog({ kind: 'add' })}>
                                Ajouter une bibliothèque
                            </button>
                            <button type="button" class="focusable mb-2 rounded bg-white/5 px-4 py-2 text-soft" data-nav onClick={() => act(api('/Library/Refresh', { method: 'POST' }), false)}>
                                Actualiser toutes les médiathèques
                            </button>
                        </div>
                        <div class="flex flex-wrap -ml-4 -mb-4 *:ml-4 *:mb-4">
                            <For each={list()}>{(folder) => <LibraryCard folder={folder} open={setDialog} act={act} />}</For>
                        </div>
                    </div>
                </Show>
                <Show when={tab() === 'display'}>
                    <ConfigForm path="/System/Configuration" value={loaded(system)} error={system.error} fields={DISPLAY} onSaved={(n) => mutate(n)} />
                </Show>
                <Show when={tab() === 'metadata'}>
                    <ConfigForm path="/System/Configuration" value={loaded(system)} error={system.error ?? locale.error()} fields={metadata()} onSaved={(n) => mutate(n)} />
                </Show>
                <Show when={tab() === 'nfo'}>
                    <p class="text-muted">Aucun réglage NFO n'est exposé par la configuration du serveur.</p>
                </Show>
            </div>
            <Show when={dialog()}>
                {(d) => <LibraryDialog dialog={d()} folders={list()} close={() => setDialog()} done={act} />}
            </Show>
        </AdminLayout>
    );
}
