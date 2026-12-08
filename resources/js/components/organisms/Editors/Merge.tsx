import { For, createSignal } from 'solid-js';
import { message } from '../../../lib/errors';
import { userId } from '../../../lib/api';
import { Items_indexUsersByUserId } from '../../../api/apis/Items';
import type { Item } from '../../../api/types.gen';
import { isItem } from '../../../lib/items';
import type { Entry } from '../../../lib/items';
import { Versions_merge, Versions_split } from '../../../api/apis/Versions';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import TextField from '../../molecules/TextField';
import type { EditorProps } from './Dialog';
import { t } from '../../../lib/i18n';

export default function Merge(props: EditorProps) {
    const id = props.item.Id;
    const versions = Number(props.item.MediaSourceCount ?? 1);
    const [term, setTerm] = createSignal(props.item.Name);
    const [results, setResults] = createSignal<Item[] | null>(null);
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
            setError(t('item.editor.merge.failed', { message: message(e) }));
            setBusy(false);
        }
    };
    const search = async () => {
        setError(null);
        try {
            const found = await Items_indexUsersByUserId({
                path: { userId: userId() },
                query: { recursive: true, includeItemTypes: props.item.Type, searchTerm: term(), limit: 30, fields: 'Path,MediaSourceCount' },
            });
            const listed: Entry[] = found.Items;
            setResults(listed.filter(isItem).filter((i) => i.Id !== id));
        } catch (e) {
            setError(t('item.editor.merge.searchFailed', { message: message(e) }));
        }
    };

    return (
        <Dialog
            title={t('item.editor.merge.title', { name: props.item.Name })}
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
                        {t('item.editor.merge.merge')}
                    </button>
                    <button type="button" data-nav onClick={props.onClose}>
                        {t('common.close')}
                    </button>
                </>
            }
        >
            <Alert text={error()} />
            {versions > 1 && (
                <>
                    <p class="text-soft">{t('item.editor.merge.count', { count: versions })}</p>
                    <button
                        type="button"
                        class="danger"
                        data-nav
                        disabled={busy()}
                        onClick={() => void run(() => Versions_split({ path: { itemId: id } }))}
                    >
                        {t('item.editor.merge.split')}
                    </button>
                </>
            )}
            <p class="text-soft">{t('item.editor.merge.hint')}</p>
            <div class="flex items-end space-x-2">
                <div class="flex-1" onKeyDown={(e) => e.key === 'Enter' && void search()}>
                    <TextField label={t('item.editor.merge.term')} value={term()} onInput={setTerm} />
                </div>
                <button type="button" data-nav onClick={() => void search()}>
                    {t('common.search')}
                </button>
            </div>
            {results()?.length === 0 && <p class="text-soft">{t('item.editor.merge.none')}</p>}
            <ul>
                <For each={results() ?? []}>
                    {(i) => (
                        <li>
                            <label class="surface flex items-center space-x-3 px-3 py-2">
                                <input type="checkbox" data-nav checked={chosen().includes(i.Id)} onChange={() => setChosen(chosen().includes(i.Id) ? chosen().filter((x) => x !== i.Id) : [...chosen(), i.Id])} />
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
