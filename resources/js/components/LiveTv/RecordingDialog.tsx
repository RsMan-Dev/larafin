import { For, Show, createSignal } from 'solid-js';
import { api } from '../../api';
import Dialog from '../Dialog';
import { cancelSeriesTimer, cancelTimer, defaults, refresh } from './data';
import type { Program, SeriesTimer, Timer } from './data';

const DAYS: [string, string][] = [
    ['Monday', 'Lundi'],
    ['Tuesday', 'Mardi'],
    ['Wednesday', 'Mercredi'],
    ['Thursday', 'Jeudi'],
    ['Friday', 'Vendredi'],
    ['Saturday', 'Samedi'],
    ['Sunday', 'Dimanche'],
];
const KEEP: [string, string][] = [
    ['UntilDeleted', 'Jusqu\'à suppression manuelle'],
    ['UntilSpaceNeeded', 'Jusqu\'à manque de place'],
    ['UntilWatched', 'Jusqu\'à visionnage'],
];

const field = 'rounded-xl border border-line bg-panel px-3 py-2 text-white';

function Check(props: { label: string; checked: boolean; onChange: (v: boolean) => void }) {
    return (
        <label class="flex items-center space-x-3 text-sm">
            <input type="checkbox" class="focusable h-4 w-4" data-nav checked={props.checked} onChange={(e) => props.onChange(e.currentTarget.checked)} />
            <span>{props.label}</span>
        </label>
    );
}

/** The recording options of a programme (new), of a timer or of a series timer (existing); padding is shown in minutes. */
export default function RecordingDialog(props: { program?: Program; timer?: Timer; series?: SeriesTimer; onClose: () => void }) {
    const existing = () => props.timer ?? props.series;
    const [pre, setPre] = createSignal(Math.round((existing()?.PrePaddingSeconds ?? 0) / 60));
    const [post, setPost] = createSignal(Math.round((existing()?.PostPaddingSeconds ?? 0) / 60));
    const [asSeries, setAsSeries] = createSignal(Boolean(props.series));
    const [rule, setRule] = createSignal<SeriesTimer | undefined>(props.series);
    const [busy, setBusy] = createSignal(false);
    const [error, setError] = createSignal('');
    const isSeries = () => asSeries() && rule();

    // The server's defaults (padding of the DVR options, every day, new episodes only) fill a new rule.
    const loadRule = async (on: boolean) => {
        setAsSeries(on);
        if (on && !rule()) {
            const d = await defaults(props.program?.Id);
            setRule(d);
            setPre(Math.round(d.PrePaddingSeconds / 60));
            setPost(Math.round(d.PostPaddingSeconds / 60));
        }
    };
    const patch = (next: Partial<SeriesTimer>) => setRule((r) => r && { ...r, ...next });
    const toggleDay = (name: string, on: boolean) => patch({ Days: DAYS.map(([d]) => d).filter((d) => (d === name ? on : rule()?.Days.includes(d))) });

    const save = async (e: SubmitEvent) => {
        e.preventDefault();
        setBusy(true);
        setError('');
        const padding = { PrePaddingSeconds: pre() * 60, PostPaddingSeconds: post() * 60 };
        try {
            if (props.timer) {
                await api(`/LiveTv/Timers/${props.timer.Id}`, { method: 'POST', body: { ...props.timer, ...padding } });
            } else if (isSeries()) {
                const body = { ...rule(), ...padding };
                await api(props.series ? `/LiveTv/SeriesTimers/${props.series.Id}` : '/LiveTv/SeriesTimers', { method: 'POST', body });
            } else if (props.program) {
                const p = props.program;
                await api('/LiveTv/Timers', {
                    method: 'POST',
                    body: { ChannelId: p.ChannelId, ProgramId: p.Id, Name: p.Name, StartDate: p.StartDate, EndDate: p.EndDate, ...padding },
                });
            }
            await refresh();
            props.onClose();
        } catch (err) {
            setError(`Erreur : ${err}`);
        } finally {
            setBusy(false);
        }
    };

    const remove = () => (props.timer ? cancelTimer(props.timer.Id) : cancelSeriesTimer(props.series!.Id)).then(props.onClose, (err) => setError(`Erreur : ${err}`));
    const title = () => (props.series ? 'Modifier la série' : props.timer ? 'Modifier l\'enregistrement' : 'Enregistrer');

    return (
        <Dialog title={title()} onClose={props.onClose} footer={<button type="button" class="btn" data-nav onClick={props.onClose}>Fermer</button>}>
            <form class="grid gap-3" onSubmit={save}>
                <p class="text-sm text-muted">{existing()?.Name ?? props.program?.Name}</p>
                <Show when={props.program?.IsSeries && !existing()}>
                    <Check label="Enregistrer la série" checked={asSeries()} onChange={loadRule} />
                </Show>
                <label class="grid gap-1 text-sm">
                    Marge avant (minutes)
                    <input type="number" min="0" class={field} data-nav value={pre()} onInput={(e) => setPre(Number(e.currentTarget.value))} />
                </label>
                <label class="grid gap-1 text-sm">
                    Marge après (minutes)
                    <input type="number" min="0" class={field} data-nav value={post()} onInput={(e) => setPost(Number(e.currentTarget.value))} />
                </label>
                <Show when={isSeries() ? rule() : undefined}>
                    {(r) => (
                        <>
                            <Check label="Seulement les nouveaux épisodes" checked={r().RecordNewOnly} onChange={(v) => patch({ RecordNewOnly: v })} />
                            <Check label="Ignorer les épisodes déjà dans la bibliothèque" checked={r().SkipEpisodesInLibrary} onChange={(v) => patch({ SkipEpisodesInLibrary: v })} />
                            <Check label="Toutes les chaînes" checked={r().RecordAnyChannel} onChange={(v) => patch({ RecordAnyChannel: v })} />
                            <Check label="À toute heure" checked={r().RecordAnyTime} onChange={(v) => patch({ RecordAnyTime: v })} />
                            <div class="flex flex-wrap gap-x-4 gap-y-2">
                                <For each={DAYS}>{([d, label]) => <Check label={label} checked={r().Days.includes(d)} onChange={(v) => toggleDay(d, v)} />}</For>
                            </div>
                            <label class="grid gap-1 text-sm">
                                Conserver
                                <select class={field} data-nav value={r().KeepUntil} onChange={(e) => patch({ KeepUntil: e.currentTarget.value })}>
                                    <For each={KEEP}>{([v, label]) => <option value={v}>{label}</option>}</For>
                                </select>
                            </label>
                            <label class="grid gap-1 text-sm">
                                Nombre maximal d'enregistrements (0 : illimité)
                                <input type="number" min="0" class={field} data-nav value={r().KeepUpTo} onInput={(e) => patch({ KeepUpTo: Number(e.currentTarget.value) })} />
                            </label>
                        </>
                    )}
                </Show>
                <Show when={error()}>
                    <p role="alert" class="rounded bg-red-950/60 px-3 py-2 text-sm text-red-200">{error()}</p>
                </Show>
                <div class="flex flex-wrap justify-end gap-2">
                    <Show when={existing()}>
                        <button type="button" class="btn danger" data-nav onClick={remove}>
                            {props.series ? 'Annuler la série' : 'Annuler l\'enregistrement'}
                        </button>
                    </Show>
                    <button type="submit" class="btn primary" data-nav disabled={busy()}>
                        Enregistrer
                    </button>
                </div>
            </form>
        </Dialog>
    );
}
