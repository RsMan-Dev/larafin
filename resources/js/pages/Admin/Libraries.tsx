import { For, Show, createResource, createSignal } from 'solid-js';
import { t } from '../../lib/i18n';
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
const TABS = (): [Tab, string][] => [
    ['folders', t('admin.libraries.folders')],
    ['display', t('admin.libraries.display')],
    ['metadata', t('admin.libraries.metadata')],
    ['nfo', t('admin.libraries.nfo')],
];
const DISPLAY = (): Field[] => [
    { key: 'EnableFolderView', label: t('admin.libraries.folderView'), kind: 'bool' },
    { key: 'DisplaySpecialsWithinSeasons', label: t('admin.libraries.specials'), kind: 'bool' },
    { key: 'EnableGroupingMoviesIntoCollections', label: t('admin.libraries.groupMovies'), hint: t('admin.libraries.groupMoviesHelp'), kind: 'bool' },
    { key: 'EnableGroupingShowsIntoCollections', label: t('admin.libraries.groupShows'), kind: 'bool' },
    { key: 'EnableExternalContentInSuggestions', label: t('admin.libraries.externalSuggestions'), hint: t('admin.libraries.externalSuggestionsHelp'), kind: 'bool' },
];
const CHAPTERS = (): Field[] => [
    { key: 'DummyChapterDuration', label: t('admin.libraries.chapterDuration'), kind: 'number' },
    { key: 'ChapterImageResolution', label: t('admin.libraries.chapterResolution'), hint: t('admin.libraries.chapterResolutionHelp'), kind: 'text' },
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
            (e) => setError(t('admin.libraries.error', { error: String(e) })),
        );
    return (
        <AdminLayout section="libraries" title={t('admin.libraries.title')}>
            <div class="grid gap-6">
                <SubTabs tabs={TABS()} current={tab()} pick={setTab} />
                <Alert text={error() || (folders.error && t('admin.libraries.error', { error: String(folders.error) }))} />
                {tab() === 'folders' && (
                    <div class="grid gap-4">
                        <div class="wrap">
                            <button type="button" class="primary mb-2" data-nav onClick={() => setDialog({ kind: 'add' })}>
                                {t('admin.libraries.add')}
                            </button>
                            <button type="button" class="mb-2" data-nav onClick={() => act(System_refreshLibraries(), false)}>
                                {t('admin.libraries.refreshAll')}
                            </button>
                        </div>
                        <div class="flex flex-wrap -ml-4 -mb-4 *:ml-4 *:mb-4">
                            <For each={list()}>{(folder) => <LibraryCard folder={folder} open={setDialog} act={act} />}</For>
                        </div>
                    </div>
                )}
                {tab() === 'display' && (
                    <ConfigForm value={loaded(system)} error={system.error} fields={DISPLAY()} save={(d) => Dashboard_update({ body: d })} onSaved={mutate} />
                )}
                {tab() === 'metadata' && (
                    <ConfigForm
                        value={loaded(system)}
                        error={system.error ?? locale.error()}
                        fields={[
                            { key: 'PreferredMetadataLanguage', label: t('admin.libraries.metadataLanguage'), hint: t('admin.general.metadataLanguageHelp'), kind: 'select', options: locale.language() },
                            { key: 'MetadataCountryCode', label: t('admin.libraries.country'), hint: t('admin.general.metadataCountryHelp'), kind: 'select', options: locale.country() },
                            ...CHAPTERS(),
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
