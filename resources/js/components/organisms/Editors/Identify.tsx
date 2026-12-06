import { For, Show, createResource, createSignal } from 'solid-js';
import { api } from '../../../lib/api';
import Alert from '../../atoms/Alert';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import TextField from '../../molecules/TextField';
import type { EditorProps } from './Dialog';

type Match = {
    Name?: string;
    ProviderIds?: Record<string, string>;
    ProductionYear?: number;
    PremiereDate?: string;
    ImageUrl?: string;
    SearchProviderName?: string;
    Overview?: string;
};
type IdInfo = { Name: string; Key: string; Type?: string };

export default function Identify(props: EditorProps) {
    const kind = props.item.Type;
    const [infos] = createResource(() => api<IdInfo[]>(`/Items/${props.item.Id}/ExternalIdInfos`));
    const [name, setName] = createSignal(props.item.Name);
    const [year, setYear] = createSignal(props.item.ProductionYear ? String(props.item.ProductionYear) : '');
    const [ids, setIds] = createSignal<Record<string, string>>({});
    const [matches, setMatches] = createSignal<Match[] | null>(null);
    const [replaceImages, setReplaceImages] = createSignal(false);
    const [busy, setBusy] = createSignal(false);
    const [error, setError] = createSignal<string | null>(null);

    const search = async () => {
        setBusy(true);
        setError(null);
        try {
            const providerIds = Object.fromEntries(Object.entries(ids()).filter(([, v]) => v.trim()));
            setMatches(
                await api<Match[]>(`/Items/RemoteSearch/${kind}`, {
                    method: 'POST',
                    body: {
                        SearchInfo: { Name: name() || undefined, Year: year() ? Number(year()) : undefined, ProviderIds: providerIds },
                        ItemId: props.item.Id,
                        IncludeDisabledProviders: true,
                    },
                }),
            );
        } catch (e) {
            setError(`Recherche impossible (${(e as Error).message}).`);
        } finally {
            setBusy(false);
        }
    };
    const apply = async (match: Match) => {
        setBusy(true);
        setError(null);
        try {
            await api(`/Items/RemoteSearch/Apply/${props.item.Id}`, {
                method: 'POST',
                query: { ReplaceAllImages: replaceImages() },
                body: match,
            });
            props.onChange();
            props.onClose();
        } catch (e) {
            setError(`Application impossible (${(e as Error).message}).`);
            setBusy(false);
        }
    };

    return (
        <Dialog title={`Identifier : ${props.item.Name}`} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>Fermer</button>}>
            <p class="text-soft">Saisissez au moins une information pour rechercher l'élément en ligne.</p>
            <div class="grid grid-cols-2 gap-3">
                <TextField label="Nom" value={name()} onInput={setName} />
                <TextField label="Année" type="number" value={year()} onInput={setYear} />
                <For each={(infos() ?? []).filter((x) => !x.Type || x.Type === kind)}>
                    {(info) => (
                        <TextField
                            label={`Identifiant ${info.Name}`}
                            value={ids()[info.Key]}
                            onInput={(v) => setIds({ ...ids(), [info.Key]: v })}
                        />
                    )}
                </For>
            </div>
            <div class="flex items-center space-x-4">
                <button type="button" class="primary" data-nav disabled={busy()} onClick={() => void search()}>
                    Rechercher
                </button>
                <CheckField label="Remplacer les images existantes" checked={replaceImages()} onChange={setReplaceImages} />
            </div>
            <Alert text={error()} />
            <Show when={matches()?.length === 0}>
                <p class="text-soft">Aucun résultat.</p>
            </Show>
            <ul>
                <For each={matches() ?? []}>
                    {(m) => (
                        <li>
                            <button type="button" class="bare surface focusable flex w-full space-x-3 p-2 text-left" data-nav onClick={() => void apply(m)}>
                                <Show when={m.ImageUrl} fallback={<div class="h-20 w-14 shrink-0 rounded bg-black/30" />}>
                                    <img class="h-20 w-14 shrink-0 rounded object-cover" loading="lazy" src={m.ImageUrl} alt="" />
                                </Show>
                                <span class="min-w-0">
                                    <span class="block font-medium">
                                        {m.Name} {m.ProductionYear ? `(${m.ProductionYear})` : ''}
                                    </span>
                                    <span class="block text-xs text-muted">{m.SearchProviderName}</span>
                                    <span class="line-clamp-2 block text-sm text-soft">{m.Overview}</span>
                                </span>
                            </button>
                        </li>
                    )}
                </For>
            </ul>
        </Dialog>
    );
}
