import { For, Show, createEffect, createResource, createSignal } from 'solid-js';
import { createStore } from 'solid-js/store';
import { userId } from '../../../lib/api';
import { isItem } from '../../../lib/items';
import { Items_showForUser } from '../../../api/apis/Items';
import { Edit_editor, Edit_update } from '../../../api/apis/Edit';
import type { ItemInput } from '../../../api/types.gen';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import SelectField from '../../molecules/SelectField';
import TagInput from '../../molecules/TagInput';
import TextField from '../../molecules/TextField';
import type { EditorProps } from './Dialog';

const STATUSES = ['', 'Continuing', 'Ended', 'Unreleased'];

const day = (iso?: string | null) => (iso ? iso.slice(0, 10) : '');
const num = (v: string) => (v.trim() === '' ? undefined : Number(v));
const sorted = (opts: { value: string; name: string }[]): [string, string][] => [['', ''], ...opts.map((o): [string, string] => [o.value, o.name])];

export default function Metadata(props: EditorProps) {
    const kind = props.item.Type;
    const [data] = createResource(async () => {
        const [item, options] = await Promise.all([
            Items_showForUser({ path: { userId: userId(), itemId: props.item.Id } }),
            Edit_editor({ path: { itemId: props.item.Id } }),
        ]);
        return { item, options };
    });
    const [form, setForm] = createStore<ItemInput>({});
    const [error, setError] = createSignal<string | null>(null);
    const [saving, setSaving] = createSignal(false);
    const [ready, setReady] = createSignal(false);
    const start = () => {
        const d = data();
        if (!d || ready()) return;
        const item = d.item;
        if (!isItem(item)) return;
        setForm({
            Name: item.Name,
            OriginalTitle: item.OriginalTitle,
            OriginalLanguage: item.OriginalLanguage,
            Overview: item.Overview,
            Taglines: [...(item.Taglines ?? [])],
            ProductionYear: item.ProductionYear,
            PremiereDate: item.PremiereDate,
            EndDate: item.EndDate,
            Status: item.Status,
            IndexNumber: item.IndexNumber,
            ParentIndexNumber: item.ParentIndexNumber,
            CommunityRating: item.CommunityRating,
            CriticRating: item.CriticRating,
            OfficialRating: item.OfficialRating,
            Genres: [...(item.Genres ?? [])],
            Tags: [...(item.Tags ?? [])],
            Studios: (item.Studios ?? []).map((s) => ({ ...s })),
            ProviderIds: { ...(item.ProviderIds ?? {}) },
        });
        setReady(true);
    };

    createEffect(start);

    const save = async () => {
        setSaving(true);
        setError(null);
        try {
            const body: ItemInput = { ...form, Studios: (form.Studios ?? []).map((s) => ({ Name: s.Name })) };
            await Edit_update({ path: { itemId: props.item.Id }, body });
            props.onChange();
            props.onClose();
        } catch (e) {
            setError(`Enregistrement impossible (${(e as Error).message}).`);
        } finally {
            setSaving(false);
        }
    };
    const isSeries = kind === 'Series';
    const numbered = ['Episode', 'Season', 'Audio', 'Video', 'MusicVideo'].includes(kind);

    return (
        <Dialog
            title={`Modifier les métadonnées : ${props.item.Name}`}
            onClose={props.onClose}
            footer={
                <>
                    <button type="button" class="primary" data-nav disabled={!ready() || saving()} onClick={() => void save()}>
                        Enregistrer
                    </button>
                    <button type="button" data-nav onClick={props.onClose}>
                        Fermer
                    </button>
                </>
            }
        >
            <Alert text={error() ?? (data.error ? 'Chargement impossible.' : null)} />
            {data.loading && <p class="text-soft">Chargement…</p>}
            <Show when={ready() && data()}>
                {(d) => (
                    <>
                        <TextField label="Nom" value={form.Name} onInput={(v) => setForm('Name', v)} />
                        <TextField label="Titre original" value={form.OriginalTitle} onInput={(v) => setForm('OriginalTitle', v)} />
                        <TextField label="Titre de tri" value={form.ForcedSortName} onInput={(v) => setForm('ForcedSortName', v)} />
                        <div class="grid grid-cols-2 gap-3">
                            <TextField label="Date de sortie" type="date" value={day(form.PremiereDate)} onInput={(v) => setForm('PremiereDate', v)} />
                            <TextField label="Année" type="number" value={form.ProductionYear} onInput={(v) => setForm('ProductionYear', num(v))} />
                            {isSeries && (
                                <>
                                    <TextField label="Date de fin" type="date" value={day(form.EndDate)} onInput={(v) => setForm('EndDate', v)} />
                                    <SelectField
                                        label="Statut"
                                        value={form.Status}
                                        options={STATUSES.map((s): [string, string] => [s, s])}
                                        onChange={(v) => setForm('Status', v)}
                                    />
                                </>
                            )}
                            {numbered && (
                                <>
                                    <TextField label="Numéro" type="number" value={form.IndexNumber} onInput={(v) => setForm('IndexNumber', num(v))} />
                                    {kind !== 'Season' && (
                                        <TextField
                                            label="Numéro de saison / disque"
                                            type="number"
                                            value={form.ParentIndexNumber}
                                            onInput={(v) => setForm('ParentIndexNumber', num(v))}
                                        />
                                    )}
                                </>
                            )}
                            <TextField label="Note du public" type="number" value={form.CommunityRating} onInput={(v) => setForm('CommunityRating', num(v))} />
                            <TextField label="Note de la critique" type="number" value={form.CriticRating} onInput={(v) => setForm('CriticRating', num(v))} />
                        </div>
                        <SelectField
                            label="Classification d'âge"
                            value={form.OfficialRating}
                            options={sorted(d().options.ParentalRatingOptions.map((r) => ({ value: r.Name, name: r.Name })))}
                            onChange={(v) => setForm('OfficialRating', v)}
                        />
                        <TagInput label="Slogans" values={form.Taglines ?? []} onChange={(v) => setForm('Taglines', v)} />
                        <label class="block">
                            <span class="label">Résumé</span>
                            <textarea
                                class="mt-1 h-32 w-full"
                                data-nav
                                value={form.Overview ?? ''}
                                onInput={(e) => setForm('Overview', e.currentTarget.value)}
                            />
                        </label>
                        <TagInput label="Genres" values={form.Genres ?? []} onChange={(v) => setForm('Genres', v)} />
                        <TagInput label="Tags" values={form.Tags ?? []} onChange={(v) => setForm('Tags', v)} />
                        <TagInput
                            label="Studios"
                            values={(form.Studios ?? []).map((s) => s.Name ?? '')}
                            onChange={(v) => setForm('Studios', v.map((Name) => ({ Name, Id: '' })))}
                        />
                        <For each={d().options.ExternalIdInfos.filter((x) => !x.Type || x.Type === kind)}>
                            {(info) => (
                                <TextField
                                    label={`Identifiant ${info.Name}`}
                                    value={form.ProviderIds?.[info.Key]}
                                    onInput={(v) => setForm('ProviderIds', info.Key, v)}
                                />
                            )}
                        </For>
                    </>
                )}
            </Show>
        </Dialog>
    );
}
