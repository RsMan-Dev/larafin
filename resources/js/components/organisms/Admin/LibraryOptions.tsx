import { For, Show, createMemo, createResource, createSignal } from 'solid-js';
import { Libraries_options } from '../../../api/apis/Libraries';
import { Providers_availableOptions } from '../../../api/apis/Providers';
import type { Choice } from '../../../api/types.gen';
import type { VirtualFolder } from '../../molecules/LibraryCard';
import CheckField from '../../molecules/CheckField';
import ConfigForm, { type Field, type Obj } from './ConfigForm';
import { locales } from './locales';
import { message } from '../../../lib/errors';
import { t } from '../../../lib/i18n';
import Alert from '../../atoms/Alert';

const KINDS = new Set(['tvshows']);
const FIELDS = (kind: string, lang: [string, string][], country: [string, string][]): Field[] => [
    { key: 'Enabled', label: t('adminui.libraryOptions.enabled'), kind: 'bool' },
    { key: 'EnablePhotos', label: t('adminui.libraryOptions.enablePhotos'), kind: 'bool' },
    { key: 'EnableRealtimeMonitor', label: t('adminui.libraryOptions.realtimeMonitor'), kind: 'bool' },
    { key: 'SaveLocalMetadata', label: t('adminui.libraryOptions.saveLocal'), kind: 'bool' },
    { key: 'EnableInternetProviders', label: t('adminui.libraryOptions.internetProviders'), kind: 'bool' },
    { key: 'AutomaticallyAddToCollection', label: t('adminui.libraryOptions.addToCollection'), kind: 'bool' },
    { key: 'EnableEmbeddedTitles', label: t('adminui.libraryOptions.embeddedTitles'), kind: 'bool' },
    { key: 'EnableChapterImageExtraction', label: t('adminui.libraryOptions.chapterImages'), kind: 'bool' },
    { key: 'ExtractChapterImagesDuringLibraryScan', label: t('adminui.libraryOptions.chapterImagesScan'), kind: 'bool' },
    { key: 'EnableTrickplayImageExtraction', label: t('adminui.libraryOptions.trickplay'), kind: 'bool' },
    { key: 'ExtractTrickplayImagesDuringLibraryScan', label: t('adminui.libraryOptions.trickplayScan'), kind: 'bool' },
    { key: 'SaveTrickplayWithMedia', label: t('adminui.libraryOptions.trickplaySave'), kind: 'bool' },
    { key: 'SaveSubtitlesWithMedia', label: t('adminui.libraryOptions.subtitlesSave'), kind: 'bool' },
    { key: 'SaveLyricsWithMedia', label: t('adminui.libraryOptions.lyricsSave'), kind: 'bool' },
    { key: 'SkipSubtitlesIfEmbeddedSubtitlesPresent', label: t('adminui.libraryOptions.skipEmbeddedSubs'), kind: 'bool' },
    { key: 'SkipSubtitlesIfAudioTrackMatches', label: t('adminui.libraryOptions.skipAudioMatch'), kind: 'bool' },
    { key: 'RequirePerfectSubtitleMatch', label: t('adminui.libraryOptions.perfectMatch'), kind: 'bool' },
    { key: 'PreferNonstandardArtistsTag', label: t('adminui.libraryOptions.preferArtists'), kind: 'bool' },
    ...(KINDS.has(kind)
        ? ([
              { key: 'EnableAutomaticSeriesGrouping', label: t('adminui.libraryOptions.groupSeries'), kind: 'bool' },
              { key: 'EnableEmbeddedEpisodeInfos', label: t('adminui.libraryOptions.embeddedEpisodes'), kind: 'bool' },
          ] as Field[])
        : []),
    { key: 'PreferredMetadataLanguage', label: t('adminui.libraryOptions.preferredLanguage'), kind: 'select', options: [['', t('adminui.libraryOptions.default')], ...lang] },
    { key: 'MetadataCountryCode', label: t('adminui.libraryOptions.countryCode'), kind: 'select', options: [['', t('adminui.libraryOptions.default')], ...country] },
    { key: 'AutomaticRefreshIntervalDays', label: t('adminui.libraryOptions.refreshDays'), kind: 'number' },
    {
        key: 'AllowEmbeddedSubtitles',
        label: t('adminui.libraryOptions.embeddedSubs'),
        kind: 'select',
        options: [['AllowAll', t('adminui.libraryOptions.allowAll')], ['AllowText', t('adminui.libraryOptions.allowText')], ['AllowImage', t('adminui.libraryOptions.allowImage')], ['AllowNone', t('common.none')]],
    },
    ...(KINDS.has(kind)
        ? ([{ key: 'SeasonZeroDisplayName', label: t('adminui.libraryOptions.seasonZero'), kind: 'text', wide: true }] as Field[])
        : []),
];

/** Checkboxes over a list of provider names; enabled ones are kept in the order the server offers them. */
function Providers(props: { title: string; all: string[]; on: string[]; change: (on: string[]) => void }) {
    return (
        <>
            <h3 class="form-section">{props.title}</h3>
            <div class="form-checks">
                <For each={props.all}>
                    {(name) => (
                        <CheckField
                            label={name}
                            checked={props.on.includes(name)}
                            onChange={(on) => props.change(props.all.filter((n) => (n === name ? on : props.on.includes(n))))}
                        />
                    )}
                </For>
            </div>
        </>
    );
}

/** The per-library options of jellyfin-web's library editor; every save posts the whole options document. */
export default function LibraryOptions(props: { folder?: VirtualFolder & { ItemId?: string }; done: (call: Promise<unknown>, reload?: boolean) => void }) {
    const kind = () => props.folder?.CollectionType ?? '';
    const [current, setCurrent] = createSignal<Obj>(props.folder?.LibraryOptions ?? {});
    const [error, setError] = createSignal('');
    const locale = locales(() => true);
    const [available] = createResource(() => Providers_availableOptions({ query: { libraryContentType: kind() || undefined } }));
    const fields = createMemo(() => FIELDS(kind(), locale.language(), locale.country()));
    const post = (next: Obj) =>
        Libraries_options({ body: { Id: props.folder?.ItemId, LibraryOptions: next } }).then(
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
    const stage = (patch: Obj) => setDraft((d) => ({ ...d, ...patch }));

    return (
        <div class="grid gap-6">
            <Alert text={error() || (available.error && message(available.error))} />
            <ConfigForm
                value={{ PreferredMetadataLanguage: '', MetadataCountryCode: '', ...current() }}
                error={locale.error()}
                fields={fields()}
                save={(d) => post({ ...current(), ...d, TypeOptions: merged().TypeOptions, MetadataSavers: merged().MetadataSavers, DisabledLocalMetadataReaders: merged().DisabledLocalMetadataReaders })}
                onSaved={() => {}}
            />
            <Show when={available()}>
                {(a) => (
                    <section class="form-grid">
                        <h3 class="form-section">{t('adminui.libraryOptions.providers')}</h3>
                        <Providers
                            title={t('adminui.libraryOptions.metadataReaders')}
                            all={a().MetadataReaders.map((c) => c.Name)}
                            on={a().MetadataReaders.map((c) => c.Name).filter((n) => !(merged().DisabledLocalMetadataReaders ?? []).includes(n))}
                            change={(on) => stage({ DisabledLocalMetadataReaders: a().MetadataReaders.map((c) => c.Name).filter((n) => !on.includes(n)) })}
                        />
                        <Providers
                            title={t('adminui.libraryOptions.metadataSavers')}
                            all={a().MetadataSavers.map((c) => c.Name)}
                            on={merged().MetadataSavers ?? a().MetadataSavers.filter((c) => c.DefaultEnabled).map((c) => c.Name)}
                            change={(on) => stage({ MetadataSavers: on })}
                        />
                        <For each={a().TypeOptions}>
                            {(o) => (
                                <>
                                    <h3 class="form-section">{o.Type}</h3>
                                    <Providers
                                        title={t('adminui.libraryOptions.metadataFetchers')}
                                        all={o.MetadataFetchers.map((c) => c.Name)}
                                        on={enabled(o.Type, 'MetadataFetchers', o.MetadataFetchers)}
                                        change={(on) => stage({ TypeOptions: setType(o.Type, { MetadataFetchers: on, MetadataFetcherOrder: o.MetadataFetchers.map((c) => c.Name) }).TypeOptions })}
                                    />
                                    <Providers
                                        title={t('adminui.libraryOptions.imageFetchers')}
                                        all={o.ImageFetchers.map((c) => c.Name)}
                                        on={enabled(o.Type, 'ImageFetchers', o.ImageFetchers)}
                                        change={(on) => stage({ TypeOptions: setType(o.Type, { ImageFetchers: on, ImageFetcherOrder: o.ImageFetchers.map((c) => c.Name) }).TypeOptions })}
                                    />
                                </>
                            )}
                        </For>
                        <div class="form-actions">
                            <button type="button" class="primary" data-nav onClick={() => post(merged()).then(() => setDraft({}), () => {})}>
                                {t('adminui.libraryOptions.saveProviders')}
                            </button>
                        </div>
                    </section>
                )}
            </Show>
        </div>
    );
}
