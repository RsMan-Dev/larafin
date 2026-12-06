import { For, Show, createMemo, createResource, createSignal } from 'solid-js';
import { api } from '../../../api';
import type { VirtualFolder } from '../C/LibraryCard';
import ConfigForm, { type Field, type Obj } from '../C/ConfigForm';
import { locales } from '../C/locales';
import { Notice, message } from '../A/shared';

type Choice = { Name: string; DefaultEnabled: boolean };
type Available = {
    MetadataSavers: Choice[];
    MetadataReaders: Choice[];
    TypeOptions: { Type: string; MetadataFetchers: Choice[]; ImageFetchers: Choice[] }[];
};

const KINDS = new Set(['tvshows']);
const FIELDS = (kind: string, lang: [string, string][], country: [string, string][]): Field[] => [
    { key: 'Enabled', label: 'Activer la bibliothèque', kind: 'bool' },
    { key: 'EnablePhotos', label: 'Afficher les photos', kind: 'bool' },
    { key: 'EnableRealtimeMonitor', label: 'Activer la surveillance en temps réel', kind: 'bool' },
    { key: 'PreferredMetadataLanguage', label: 'Langue de métadonnées préférée', kind: 'select', options: [['', 'Par défaut'], ...lang] },
    { key: 'MetadataCountryCode', label: 'Pays/Région', kind: 'select', options: [['', 'Par défaut'], ...country] },
    { key: 'AutomaticRefreshIntervalDays', label: 'Actualiser les métadonnées automatiquement tous les N jours (0 = jamais)', kind: 'number' },
    { key: 'SaveLocalMetadata', label: 'Enregistrer les images et les métadonnées dans les dossiers de médias', kind: 'bool' },
    { key: 'EnableInternetProviders', label: 'Utiliser les fournisseurs en ligne', kind: 'bool' },
    ...(KINDS.has(kind)
        ? ([
              { key: 'SeasonZeroDisplayName', label: 'Nom d’affichage de la saison 0', kind: 'text' },
              { key: 'EnableAutomaticSeriesGrouping', label: 'Grouper automatiquement les séries réparties dans plusieurs dossiers', kind: 'bool' },
              { key: 'EnableEmbeddedEpisodeInfos', label: 'Préférer les informations d’épisode intégrées aux noms de fichiers', kind: 'bool' },
          ] as Field[])
        : []),
    { key: 'AutomaticallyAddToCollection', label: 'Ajouter automatiquement à une collection (au moins deux films du même ensemble)', kind: 'bool' },
    { key: 'EnableEmbeddedTitles', label: 'Préférer les titres intégrés aux noms de fichiers', kind: 'bool' },
    { key: 'EnableChapterImageExtraction', label: 'Extraire les images de chapitres', kind: 'bool' },
    { key: 'ExtractChapterImagesDuringLibraryScan', label: 'Extraire les images de chapitres pendant l’analyse', kind: 'bool' },
    { key: 'EnableTrickplayImageExtraction', label: 'Extraire les images trickplay', kind: 'bool' },
    { key: 'ExtractTrickplayImagesDuringLibraryScan', label: 'Extraire les images trickplay pendant l’analyse', kind: 'bool' },
    { key: 'SaveTrickplayWithMedia', label: 'Enregistrer le trickplay dans les dossiers de médias', kind: 'bool' },
    { key: 'SaveSubtitlesWithMedia', label: 'Enregistrer les sous-titres dans les dossiers de médias', kind: 'bool' },
    { key: 'SaveLyricsWithMedia', label: 'Enregistrer les paroles dans les dossiers de médias', kind: 'bool' },
    { key: 'SkipSubtitlesIfEmbeddedSubtitlesPresent', label: 'Ignorer les sous-titres si la vidéo en contient d’intégrés', kind: 'bool' },
    { key: 'SkipSubtitlesIfAudioTrackMatches', label: 'Ignorer les sous-titres si la piste audio est dans la langue de téléchargement', kind: 'bool' },
    { key: 'RequirePerfectSubtitleMatch', label: 'Exiger une correspondance parfaite des sous-titres', kind: 'bool' },
    {
        key: 'AllowEmbeddedSubtitles',
        label: 'Sous-titres intégrés autorisés',
        kind: 'select',
        options: [['AllowAll', 'Tous'], ['AllowText', 'Texte seulement'], ['AllowImage', 'Images seulement'], ['AllowNone', 'Aucun']],
    },
    { key: 'PreferNonstandardArtistsTag', label: 'Préférer la balise ARTISTS quand elle existe', kind: 'bool' },
];

const toggle = (list: string[], name: string, on: boolean) => (on ? [...new Set([...list, name])] : list.filter((n) => n !== name));

/** Checkboxes over a list of provider names; enabled ones are kept in the order the server offers them. */
function Providers(props: { title: string; all: string[]; on: string[]; change: (on: string[]) => void }) {
    return (
        <fieldset class="grid gap-1">
            <legend class="text-sm text-muted">{props.title}</legend>
            <For each={props.all}>
                {(name) => (
                    <label class="flex items-center space-x-3 py-1">
                        <input
                            type="checkbox"
                            class="focusable h-5 w-5 accent-accent"
                            data-nav
                            checked={props.on.includes(name)}
                            onChange={(e) => props.change(props.all.filter((n) => (n === name ? e.currentTarget.checked : props.on.includes(n))))}
                        />
                        {name}
                    </label>
                )}
            </For>
        </fieldset>
    );
}

/** The per-library options of jellyfin-web's library editor; every save posts the whole options document. */
export default function LibraryOptions(props: { folder?: VirtualFolder & { ItemId?: string }; done: (call: Promise<unknown>, reload?: boolean) => void }) {
    const kind = () => props.folder?.CollectionType ?? '';
    const [current, setCurrent] = createSignal<Obj>(props.folder?.LibraryOptions ?? {});
    const [error, setError] = createSignal('');
    const locale = locales(() => true);
    const [available] = createResource(() => api<Available>('/Libraries/AvailableOptions', { query: { LibraryContentType: kind() || undefined, IsNewLibrary: false } }));
    const fields = createMemo(() => FIELDS(kind(), locale.language(), locale.country()));
    const post = (next: Obj) =>
        api('/Library/VirtualFolders/LibraryOptions', { method: 'POST', body: { Id: (props.folder as { ItemId?: string }).ItemId, LibraryOptions: next } }).then(
            () => {
                setCurrent(next);
                setError('');
                props.done(Promise.resolve(), true);
            },
            (e) => {
                setError(message(e));
                throw e;
            },
        );
    const [draft, setDraft] = createSignal<Obj>({});
    const merged = () => ({ ...current(), ...draft() });
    const typeOptions = (type: string) => (merged().TypeOptions ?? []).find((t: Obj) => t.Type === type) ?? {};
    const setType = (type: string, patch: Obj) => {
        const rest = (merged().TypeOptions ?? []).filter((t: Obj) => t.Type !== type);
        return { ...merged(), TypeOptions: [...rest, { ...typeOptions(type), Type: type, ...patch }] };
    };
    const enabled = (type: string, key: string, all: Choice[]) => typeOptions(type)[key] ?? all.filter((c) => c.DefaultEnabled).map((c) => c.Name);
    const readers = (a: Available) => a.MetadataReaders.map((c) => c.Name).filter((n) => !(merged().DisabledLocalMetadataReaders ?? []).includes(n));
    const saveProviders = () => post(merged()).then(() => setDraft({}), () => {});
    const stage = (patch: Obj) => setDraft((d) => ({ ...d, ...patch }));

    return (
        <div class="grid max-h-[65vh] gap-6 overflow-y-auto pr-1">
            <Notice text={error() || (available.error && message(available.error))} />
            <ConfigForm
                path=""
                value={{ PreferredMetadataLanguage: '', MetadataCountryCode: '', ...current() }}
                error={locale.error()}
                fields={fields()}
                save={(d) => post({ ...current(), ...d, TypeOptions: merged().TypeOptions, MetadataSavers: merged().MetadataSavers, DisabledLocalMetadataReaders: merged().DisabledLocalMetadataReaders })}
                onSaved={() => {}}
            />
            <Show when={available()}>
                {(a) => (
                    <section class="grid gap-4">
                        <h3 class="font-medium">Fournisseurs</h3>
                        <Providers
                            title="Lecteurs de métadonnées locales"
                            all={a().MetadataReaders.map((c) => c.Name)}
                            on={readers(a())}
                            change={(on) => stage({ DisabledLocalMetadataReaders: a().MetadataReaders.map((c) => c.Name).filter((n) => !on.includes(n)) })}
                        />
                        <Providers
                            title="Enregistreurs de métadonnées"
                            all={a().MetadataSavers.map((c) => c.Name)}
                            on={merged().MetadataSavers ?? a().MetadataSavers.filter((c) => c.DefaultEnabled).map((c) => c.Name)}
                            change={(on) => stage({ MetadataSavers: on })}
                        />
                        <For each={a().TypeOptions}>
                            {(t) => (
                                <div class="grid gap-3">
                                    <h4 class="text-sm font-medium">{t.Type}</h4>
                                    <Providers
                                        title="Sources de métadonnées"
                                        all={t.MetadataFetchers.map((c) => c.Name)}
                                        on={enabled(t.Type, 'MetadataFetchers', t.MetadataFetchers)}
                                        change={(on) => stage({ TypeOptions: setType(t.Type, { MetadataFetchers: on, MetadataFetcherOrder: t.MetadataFetchers.map((c) => c.Name) }).TypeOptions })}
                                    />
                                    <Providers
                                        title="Sources d’images"
                                        all={t.ImageFetchers.map((c) => c.Name)}
                                        on={enabled(t.Type, 'ImageFetchers', t.ImageFetchers)}
                                        change={(on) => stage({ TypeOptions: setType(t.Type, { ImageFetchers: on, ImageFetcherOrder: t.ImageFetchers.map((c) => c.Name) }).TypeOptions })}
                                    />
                                </div>
                            )}
                        </For>
                        <button type="button" class="focusable justify-self-start rounded bg-accent px-5 py-2 font-medium text-accent-on" data-nav onClick={saveProviders}>
                            Enregistrer les fournisseurs
                        </button>
                    </section>
                )}
            </Show>
        </div>
    );
}
