import { For, Show, createSignal } from 'solid-js';
import { api, userId } from '../../../lib/api';
import type { BaseItem, ItemsResult } from '../../../types';
import { Versions_merge, Versions_split } from '../../../api/apis/Versions';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import TextField from '../../molecules/TextField';
import type { EditorProps } from './Dialog';

export default function Merge(props: EditorProps) {
    const id = props.item.Id;
    const versions = Number(props.item.MediaSourceCount ?? 1);
    const [term, setTerm] = createSignal(props.item.Name);
    const [results, setResults] = createSignal<BaseItem[] | null>(null);
    const [chosen, setChosen] = createSignal<string[]>([]);
    const [error, setError] = createSignal<string | null>(null);
    const [busy, setBusy] = createSignal(false);

    const run = async (work: () => Promise<unknown>) => {
        setBusy(true);
        setError(null);
        try {
            await work();
            props.onChange();
            props.onClose();
        } catch (e) {
            setError(`Échec (${(e as Error).message}).`);
            setBusy(false);
        }
    };
    const search = async () => {
        setError(null);
        try {
            const found = await api<ItemsResult>('/Items', {
                query: { userId: userId(), recursive: true, includeItemTypes: props.item.Type, searchTerm: term(), limit: 30, fields: 'Path,MediaSourceCount' },
            });
            setResults(found.Items.filter((i) => i.Id !== id));
        } catch (e) {
            setError(`Recherche impossible (${(e as Error).message}).`);
        }
    };
    const toggle = (other: string) => setChosen(chosen().includes(other) ? chosen().filter((x) => x !== other) : [...chosen(), other]);

    return (
        <Dialog
            title={`Versions : ${props.item.Name}`}
            onClose={props.onClose}
            footer={
                <>
                    <button
                        type="button"
                        class="btn primary"
                        data-nav
                        disabled={busy() || chosen().length === 0}
                        onClick={() => void run(() => Versions_merge({ query: { ids: [id, ...chosen()].join(',') } }))}
                    >
                        Fusionner les versions
                    </button>
                    <button type="button" data-nav onClick={props.onClose}>
                        Fermer
                    </button>
                </>
            }
        >
            <Alert text={error()} />
            <Show when={versions > 1}>
                <p class="text-soft">Cet élément regroupe {versions} versions.</p>
                <button
                    type="button"
                    class="danger"
                    data-nav
                    disabled={busy()}
                    onClick={() => void run(() => Versions_split({ path: { id } }))}
                >
                    Séparer les versions
                </button>
            </Show>
            <p class="text-soft">Cherchez les autres fichiers à regrouper avec cet élément.</p>
            <div class="flex items-end space-x-2">
                <div class="flex-1" onKeyDown={(e) => e.key === 'Enter' && void search()}>
                    <TextField label="Recherche" value={term()} onInput={setTerm} />
                </div>
                <button type="button" data-nav onClick={() => void search()}>
                    Rechercher
                </button>
            </div>
            <Show when={results()?.length === 0}>
                <p class="text-soft">Aucun résultat.</p>
            </Show>
            <ul>
                <For each={results() ?? []}>
                    {(i) => (
                        <li>
                            <label class="surface flex items-center space-x-3 px-3 py-2">
                                <input type="checkbox" data-nav checked={chosen().includes(i.Id)} onChange={() => toggle(i.Id)} />
                                <span class="min-w-0">
                                    <span class="block truncate">{i.SeriesName ? `${i.SeriesName} · ${i.Name}` : i.Name} {i.ProductionYear ? `(${i.ProductionYear})` : ''}</span>
                                    <span class="block truncate text-xs text-muted">{String(i.Path ?? '')}</span>
                                </span>
                            </label>
                        </li>
                    )}
                </For>
            </ul>
        </Dialog>
    );
}
