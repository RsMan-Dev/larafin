import { For, Show, createEffect, createResource, createSignal } from 'solid-js';
import { createStore } from 'solid-js/store';
import { api, userId } from '../../../api';
import type { BaseItem } from '../../../types';
import Dialog from '../../molecules/Dialog';
import { Choice, Input, Notice, Tags, type EditorProps } from './Dialog';

type Person = { Name: string; Type: string; Role?: string };
type Options = {
    ParentalRatingOptions: { Name: string }[];
    Countries: { TwoLetterISORegionName: string; DisplayName: string }[];
    Cultures: { TwoLetterISOLanguageName: string; DisplayName: string }[];
    ExternalIdInfos: { Name: string; Key: string; Type?: string }[];
};
type Detail = BaseItem & {
    LockData?: boolean;
    LockedFields?: string[];
    AirDays?: string[];
    AirTime?: string;
    DisplayOrder?: string;
    PreferredMetadataLanguage?: string;
    PreferredMetadataCountryCode?: string;
};

const PERSON_TYPES = ['Actor', 'Director', 'Writer', 'Producer', 'GuestStar', 'Composer', 'Conductor', 'Lyricist'];
const STATUSES = ['', 'Continuing', 'Ended', 'Unreleased'];
const DAYS = ['Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'];
const DAY_NAMES = ['Dimanche', 'Lundi', 'Mardi', 'Mercredi', 'Jeudi', 'Vendredi', 'Samedi'];
const LOCKS = [
    ['Name', 'Nom'],
    ['Overview', 'Résumé'],
    ['Genres', 'Genres'],
    ['OfficialRating', 'Classification'],
    ['Cast', 'Distribution'],
    ['Studios', 'Studios'],
    ['Tags', 'Tags'],
    ['Runtime', 'Durée'],
];
const NO_PEOPLE = ['Person', 'Genre', 'MusicGenre', 'Studio', 'Playlist', 'CollectionFolder', 'UserView'];

const day = (iso?: string) => (iso ? iso.slice(0, 10) : '');
const num = (v: string) => (v.trim() === '' ? undefined : Number(v));
const sorted = (opts: { value: string; name: string }[]) => [{ value: '', name: '' }, ...opts];

export default function Metadata(props: EditorProps) {
    const kind = props.item.Type;
    const [data] = createResource(async () => {
        const [item, options] = await Promise.all([
            api<Detail>(`/Users/${userId()}/Items/${props.item.Id}`),
            api<Options>(`/Items/${props.item.Id}/MetadataEditor`),
        ]);
        return { item, options };
    });
    const [form, setForm] = createStore<Detail>({} as Detail);
    const [error, setError] = createSignal<string | null>(null);
    const [saving, setSaving] = createSignal(false);
    const [ready, setReady] = createSignal(false);
    const start = () => {
        const d = data();
        if (!d || ready()) return;
        setForm({
            ...d.item,
            Genres: [...(d.item.Genres ?? [])],
            Tags: [...(d.item.Tags ?? [])],
            Taglines: [...(d.item.Taglines ?? [])],
            LockedFields: [...(d.item.LockedFields ?? [])],
            AirDays: [...(d.item.AirDays ?? [])],
            Studios: (d.item.Studios ?? []).map((s) => ({ ...s })),
            People: (d.item.People ?? []).map((p) => ({ ...p })),
            ProviderIds: { ...(d.item.ProviderIds ?? {}) },
        });
        setReady(true);
    };

    createEffect(start);

    const save = async () => {
        setSaving(true);
        setError(null);
        try {
            const body = {
                ...form,
                Studios: (form.Studios ?? []).map((s) => ({ Name: s.Name })),
                DateCreated: form.DateCreated ? `${day(form.DateCreated)}T00:00:00.000Z` : undefined,
            };
            await api(`/Items/${props.item.Id}`, { method: 'POST', body });
            props.onChange();
            props.onClose();
        } catch (e) {
            setError(`Enregistrement impossible (${(e as Error).message}).`);
        } finally {
            setSaving(false);
        }
    };
    const toggle = (list: string[] | undefined, v: string) =>
        (list ?? []).includes(v) ? (list ?? []).filter((x) => x !== v) : [...(list ?? []), v];
    const isSeries = kind === 'Series';
    const numbered = ['Episode', 'Season', 'Audio', 'Video', 'MusicVideo'].includes(kind);

    return (
        <Dialog
            title={`Modifier les métadonnées : ${props.item.Name}`}
            onClose={props.onClose}
            footer={
                <>
                    <button type="button" class="btn primary" data-nav disabled={!ready() || saving()} onClick={() => void save()}>
                        Enregistrer
                    </button>
                    <button type="button" class="btn" data-nav onClick={props.onClose}>
                        Fermer
                    </button>
                </>
            }
        >
            <Notice error={error() ?? (data.error ? 'Chargement impossible.' : null)} empty={data.loading && 'Chargement…'} />
            <Show when={ready() && data()}>
                {(d) => (
                    <>
                        <Input label="Nom" value={form.Name} onInput={(v) => setForm('Name', v)} />
                        <Input label="Titre original" value={form.OriginalTitle} onInput={(v) => setForm('OriginalTitle', v)} />
                        <Input label="Titre de tri" value={form.ForcedSortName as string} onInput={(v) => setForm('ForcedSortName', v)} />
                        <Input label="Date d'ajout" type="date" value={day(form.DateCreated)} onInput={(v) => setForm('DateCreated', v)} />
                        <div class="grid grid-cols-2 gap-3">
                            <Input label="Date de sortie" type="date" value={day(form.PremiereDate)} onInput={(v) => setForm('PremiereDate', v)} />
                            <Input label="Année" type="number" value={form.ProductionYear} onInput={(v) => setForm('ProductionYear', num(v))} />
                            <Show when={isSeries}>
                                <Input label="Date de fin" type="date" value={day(form.EndDate)} onInput={(v) => setForm('EndDate', v)} />
                                <Choice
                                    label="Statut"
                                    value={form.Status}
                                    options={STATUSES.map((s) => ({ value: s, name: s }))}
                                    onInput={(v) => setForm('Status', v)}
                                />
                                <Input label="Heure de diffusion" type="time" value={form.AirTime} onInput={(v) => setForm('AirTime', v)} />
                            </Show>
                            <Show when={numbered}>
                                <Input label="Numéro" type="number" value={form.IndexNumber} onInput={(v) => setForm('IndexNumber', num(v))} />
                                <Show when={kind !== 'Season'}>
                                    <Input
                                        label="Numéro de saison / disque"
                                        type="number"
                                        value={form.ParentIndexNumber}
                                        onInput={(v) => setForm('ParentIndexNumber', num(v))}
                                    />
                                </Show>
                            </Show>
                            <Input label="Note du public" type="number" value={form.CommunityRating} onInput={(v) => setForm('CommunityRating', num(v))} />
                            <Input label="Note de la critique" type="number" value={form.CriticRating} onInput={(v) => setForm('CriticRating', num(v))} />
                        </div>
                        <Show when={isSeries}>
                            <div>
                                <span class="label">Jours de diffusion</span>
                                <div class="mt-1 flex flex-wrap">
                                    <For each={DAYS}>
                                        {(name, i) => (
                                            <button
                                                type="button"
                                                class="nav-link mr-2 mb-2" aria-pressed={!!form.AirDays?.includes(name)}
                                                data-nav
                                                onClick={() => setForm('AirDays', toggle(form.AirDays, name))}
                                            >
                                                {DAY_NAMES[i()]}
                                            </button>
                                        )}
                                    </For>
                                </div>
                            </div>
                        </Show>
                        <Choice
                            label="Classification d'âge"
                            value={form.OfficialRating}
                            options={sorted(d().options.ParentalRatingOptions.map((r) => ({ value: r.Name, name: r.Name })))}
                            onInput={(v) => setForm('OfficialRating', v)}
                        />
                        <Tags label="Slogans" value={form.Taglines ?? []} onChange={(v) => setForm('Taglines', v)} />
                        <label class="block">
                            <span class="label">Résumé</span>
                            <textarea
                                class="field mt-1 h-32 w-full"
                                data-nav
                                value={form.Overview ?? ''}
                                onInput={(e) => setForm('Overview', e.currentTarget.value)}
                            />
                        </label>
                        <Tags label="Genres" value={form.Genres ?? []} onChange={(v) => setForm('Genres', v)} />
                        <Tags label="Tags" value={form.Tags ?? []} onChange={(v) => setForm('Tags', v)} />
                        <Tags
                            label="Studios"
                            value={(form.Studios ?? []).map((s) => s.Name)}
                            onChange={(v) => setForm('Studios', v.map((Name) => ({ Name, Id: '' })))}
                        />
                        <Show when={!NO_PEOPLE.includes(kind)}>
                            <PeopleList people={(form.People ?? []) as Person[]} onChange={(v) => setForm('People', v as never)} />
                        </Show>
                        <div class="grid grid-cols-2 gap-3">
                            <Choice
                                label="Langue des métadonnées"
                                value={form.PreferredMetadataLanguage}
                                options={sorted(d().options.Cultures.map((c) => ({ value: c.TwoLetterISOLanguageName, name: c.DisplayName })))}
                                onInput={(v) => setForm('PreferredMetadataLanguage', v)}
                            />
                            <Choice
                                label="Pays des métadonnées"
                                value={form.PreferredMetadataCountryCode}
                                options={sorted(d().options.Countries.map((c) => ({ value: c.TwoLetterISORegionName, name: c.DisplayName })))}
                                onInput={(v) => setForm('PreferredMetadataCountryCode', v)}
                            />
                        </div>
                        <Show when={isSeries || kind === 'Season'}>
                            <Input label="Ordre d'affichage" value={form.DisplayOrder} onInput={(v) => setForm('DisplayOrder', v)} />
                        </Show>
                        <For each={d().options.ExternalIdInfos.filter((x) => !x.Type || x.Type === kind)}>
                            {(info) => (
                                <Input
                                    label={`Identifiant ${info.Name}`}
                                    value={form.ProviderIds?.[info.Key]}
                                    onInput={(v) => setForm('ProviderIds', info.Key, v)}
                                />
                            )}
                        </For>
                        <label class="flex items-center space-x-2">
                            <input type="checkbox" data-nav checked={!!form.LockData} onChange={(e) => setForm('LockData', e.currentTarget.checked)} />
                            <span>Verrouiller l'élément pour empêcher toute modification</span>
                        </label>
                        <div>
                            <span class="label">Champs verrouillés</span>
                            <div class="mt-1 flex flex-wrap">
                                <For each={LOCKS}>
                                    {([key, name]) => (
                                        <label class="mr-3 mb-2 flex items-center space-x-1">
                                            <input
                                                type="checkbox"
                                                data-nav
                                                checked={form.LockedFields?.includes(key)}
                                                onChange={() => setForm('LockedFields', toggle(form.LockedFields, key))}
                                            />
                                            <span>{name}</span>
                                        </label>
                                    )}
                                </For>
                            </div>
                        </div>
                    </>
                )}
            </Show>
        </Dialog>
    );
}

function PeopleList(props: { people: Person[]; onChange: (v: Person[]) => void }) {
    const set = (i: number, patch: Partial<Person>) => props.onChange(props.people.map((p, j) => (j === i ? { ...p, ...patch } : p)));
    return (
        <div>
            <span class="label">Personnes</span>
            <ul>
                <For each={props.people}>
                    {(p, i) => (
                        <li class="mt-1 flex space-x-2">
                            <input class="field min-w-0 flex-1" data-nav aria-label="Nom" value={p.Name} onInput={(e) => set(i(), { Name: e.currentTarget.value })} />
                            <select class="field" data-nav aria-label="Type" onChange={(e) => set(i(), { Type: e.currentTarget.value })}>
                                <For each={PERSON_TYPES}>
                                    {(t) => (
                                        <option value={t} selected={t === p.Type}>
                                            {t}
                                        </option>
                                    )}
                                </For>
                            </select>
                            <input class="field min-w-0 flex-1" data-nav aria-label="Rôle" placeholder="Rôle" value={p.Role ?? ''} onInput={(e) => set(i(), { Role: e.currentTarget.value })} />
                            <button type="button" class="btn danger" data-nav onClick={() => props.onChange(props.people.filter((_, j) => j !== i()))}>
                                ✕
                            </button>
                        </li>
                    )}
                </For>
            </ul>
            <button type="button" class="btn mt-2" data-nav onClick={() => props.onChange([...props.people, { Name: '', Type: 'Actor' }])}>
                Ajouter une personne
            </button>
        </div>
    );
}
