import { For, Show, createResource, createSignal } from 'solid-js';
import { Libraries_index } from '../../api/apis/Libraries';
import { Dashboard_show, Dashboard_update } from '../../api/apis/Dashboard';
import { System_refreshLibraries } from '../../api/apis/System';
import AdminLayout from '../../components/templates/AdminLayout';
import ConfigForm, { type Field, loaded } from '../../components/organisms/Admin/ConfigForm';
import LibraryCard, { type Dialog } from '../../components/molecules/LibraryCard';
import LibraryDialog from '../../components/organisms/Admin/LibraryDialog';
import { locales } from '../../components/organisms/Admin/locales';
import NfoSettings from '../../components/organisms/Admin/NfoSettings';
import SubTabs from '../../components/molecules/SubTabs';
import Alert from '../../components/atoms/Alert';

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
    const [folders, { refetch }] = createResource(() => Libraries_index());
    const [system, { mutate }] = createResource(() => Dashboard_show());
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
    return (
        <AdminLayout section="libraries" title="Bibliothèques">
            <div class="grid gap-6">
                <SubTabs tabs={TABS} current={tab()} pick={setTab} />
                <Alert text={error() || (folders.error && `Erreur : ${folders.error}`)} />
                {tab() === 'folders' && (
                    <div class="grid gap-4">
                        <div class="wrap">
                            <button type="button" class="primary mb-2" data-nav onClick={() => setDialog({ kind: 'add' })}>
                                Ajouter une bibliothèque
                            </button>
                            <button type="button" class="mb-2" data-nav onClick={() => act(System_refreshLibraries(), false)}>
                                Actualiser toutes les médiathèques
                            </button>
                        </div>
                        <div class="flex flex-wrap -ml-4 -mb-4 *:ml-4 *:mb-4">
                            <For each={list()}>{(folder) => <LibraryCard folder={folder} open={setDialog} act={act} />}</For>
                        </div>
                    </div>
                )}
                {tab() === 'display' && (
                    <ConfigForm value={loaded(system)} error={system.error} fields={DISPLAY} save={(d) => Dashboard_update({ body: d })} onSaved={mutate} />
                )}
                {tab() === 'metadata' && (
                    <ConfigForm
                        value={loaded(system)}
                        error={system.error ?? locale.error()}
                        fields={[
                            { key: 'PreferredMetadataLanguage', label: 'Langue de métadonnées préférée', kind: 'select', options: locale.language() },
                            { key: 'MetadataCountryCode', label: 'Pays/Région', kind: 'select', options: locale.country() },
                            ...CHAPTERS,
                        ]}
                        save={(d) => Dashboard_update({ body: d })}
                        onSaved={mutate}
                    />
                )}
                {tab() === 'nfo' && <NfoSettings />}
            </div>
            <Show when={dialog()}>
                {(d) => <LibraryDialog dialog={d()} folders={list()} close={() => setDialog()} done={act} />}
            </Show>
        </AdminLayout>
    );
}
