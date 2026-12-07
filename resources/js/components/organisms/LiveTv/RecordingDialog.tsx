import { For, Show, createSignal } from 'solid-js';
import { Recordings_storeSeriesTimer, Recordings_storeTimer, Recordings_updateSeriesTimer, Recordings_updateTimer } from '../../../api/apis/Recordings';
import Alert from '../../atoms/Alert';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import SelectField from '../../molecules/SelectField';
import { cancelSeriesTimer, cancelTimer, defaults, refresh } from './data';
import type { SeriesTimerInput } from '../../../api/types.gen';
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

/** The recording options of a programme (new), of a timer or of a series timer (existing); padding is shown in minutes. */
export default function RecordingDialog(props: { program?: Program; timer?: Timer; series?: SeriesTimer; onClose: () => void }) {
    const existing = () => props.timer ?? props.series;
    const [pre, setPre] = createSignal(Math.round((existing()?.PrePaddingSeconds ?? 0) / 60));
    const [post, setPost] = createSignal(Math.round((existing()?.PostPaddingSeconds ?? 0) / 60));
    const [asSeries, setAsSeries] = createSignal(Boolean(props.series));
    const [rule, setRule] = createSignal<SeriesTimerInput | undefined>(props.series);
    const [busy, setBusy] = createSignal(false);
    const [error, setError] = createSignal('');
    const isSeries = () => asSeries() && rule();

    // The server's defaults (padding of the DVR options, every day, new episodes only) fill a new rule.
    const loadRule = async (on: boolean) => {
        setAsSeries(on);
        if (on && !rule()) {
            const d = await defaults(props.program?.Id);
            setRule(d);
            setPre(Math.round((d.PrePaddingSeconds ?? 0) / 60));
            setPost(Math.round((d.PostPaddingSeconds ?? 0) / 60));
        }
    };
    const patch = (next: SeriesTimerInput) => setRule((r) => r && { ...r, ...next });
    const toggleDay = (name: string, on: boolean) => patch({ Days: DAYS.map(([d]) => d).filter((d) => (d === name ? on : rule()?.Days?.includes(d))) });

    const save = async (e: SubmitEvent) => {
        e.preventDefault();
        setBusy(true);
        setError('');
        const padding = { PrePaddingSeconds: pre() * 60, PostPaddingSeconds: post() * 60 };
        try {
            if (props.timer) {
                await Recordings_updateTimer({ path: { timerId: props.timer.Id }, body: { ...props.timer, ...padding } });
            } else if (isSeries()) {
                const body = { ...rule(), ...padding };
                if (props.series) await Recordings_updateSeriesTimer({ path: { timerId: props.series.Id }, body });
                else await Recordings_storeSeriesTimer({ body });
            } else if (props.program) {
                const p = props.program;
                await Recordings_storeTimer({
                    body: { ChannelId: p.ChannelId ?? undefined, ProgramId: p.Id, Name: p.Name, StartDate: p.StartDate, EndDate: p.EndDate, ...padding },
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
        <Dialog title={title()} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>Fermer</button>}>
            <form class="grid gap-3" onSubmit={save}>
                <p class="text-sm text-muted">{existing()?.Name ?? props.program?.Name}</p>
                <Show when={props.program?.IsSeries && !existing()}>
                    <CheckField label="Enregistrer la série" checked={asSeries()} onChange={loadRule} />
                </Show>
                <label class="grid gap-1 text-sm">
                    Marge avant (minutes)
                    <input type="number" min="0" data-nav value={pre()} onInput={(e) => setPre(Number(e.currentTarget.value))} />
                </label>
                <label class="grid gap-1 text-sm">
                    Marge après (minutes)
                    <input type="number" min="0" data-nav value={post()} onInput={(e) => setPost(Number(e.currentTarget.value))} />
                </label>
                <Show when={isSeries() ? rule() : undefined}>
                    {(r) => (
                        <>
                            <CheckField label="Seulement les nouveaux épisodes" checked={r().RecordNewOnly ?? false} onChange={(v) => patch({ RecordNewOnly: v })} />
                            <CheckField label="Ignorer les épisodes déjà dans la bibliothèque" checked={r().SkipEpisodesInLibrary ?? false} onChange={(v) => patch({ SkipEpisodesInLibrary: v })} />
                            <CheckField label="Toutes les chaînes" checked={r().RecordAnyChannel ?? false} onChange={(v) => patch({ RecordAnyChannel: v })} />
                            <CheckField label="À toute heure" checked={r().RecordAnyTime ?? false} onChange={(v) => patch({ RecordAnyTime: v })} />
                            <div class="grid grid-cols-4 gap-x-4 gap-y-2">
                                <For each={DAYS}>{([d, label]) => <CheckField label={label} checked={(r().Days ?? []).includes(d)} onChange={(v) => toggleDay(d, v)} />}</For>
                            </div>
                            <SelectField label="Conserver" value={r().KeepUntil ?? ''} options={KEEP} onChange={(v) => patch({ KeepUntil: v })} />
                            <label class="grid gap-1 text-sm">
                                Nombre maximal d'enregistrements (0 : illimité)
                                <input type="number" min="0" data-nav value={r().KeepUpTo ?? 0} onInput={(e) => patch({ KeepUpTo: Number(e.currentTarget.value) })} />
                            </label>
                        </>
                    )}
                </Show>
                <Alert text={error()} />
                <div class="flex flex-wrap justify-end space-x-2">
                    <Show when={existing()}>
                        <button type="button" class="danger" data-nav onClick={remove}>
                            {props.series ? 'Annuler la série' : 'Annuler l\'enregistrement'}
                        </button>
                    </Show>
                    <button type="submit" class="primary" data-nav disabled={busy()}>
                        Enregistrer
                    </button>
                </div>
            </form>
        </Dialog>
    );
}
