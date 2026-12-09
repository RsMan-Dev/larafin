import { For, Show, createSignal } from 'solid-js';
import { Recordings_storeSeriesTimer, Recordings_storeTimer, Recordings_updateSeriesTimer, Recordings_updateTimer } from '../../../api/apis/Recordings';
import Alert from '../../atoms/Alert';
import CheckField from '../../molecules/CheckField';
import Dialog from '../../molecules/Dialog';
import SelectField from '../../molecules/SelectField';
import { cancelSeriesTimer, cancelTimer, defaults, refresh } from './data';
import type { SeriesTimerInput } from '../../../api/types.gen';
import type { Program, SeriesTimer, Timer } from './data';
import { t } from '../../../lib/i18n';

const DAYS: [string, string][] = [
    ['Monday', 'library.livetv.days.monday'],
    ['Tuesday', 'library.livetv.days.tuesday'],
    ['Wednesday', 'library.livetv.days.wednesday'],
    ['Thursday', 'library.livetv.days.thursday'],
    ['Friday', 'library.livetv.days.friday'],
    ['Saturday', 'library.livetv.days.saturday'],
    ['Sunday', 'library.livetv.days.sunday'],
];
const KEEP: [string, string][] = [
    ['UntilDeleted', 'library.livetv.keepUntil.untilDeleted'],
    ['UntilSpaceNeeded', 'library.livetv.keepUntil.untilSpaceNeeded'],
    ['UntilWatched', 'library.livetv.keepUntil.untilWatched'],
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
            try {
                const d = await defaults(props.program?.Id);
                setRule(d);
                setPre(Math.round((d.PrePaddingSeconds ?? 0) / 60));
                setPost(Math.round((d.PostPaddingSeconds ?? 0) / 60));
            } catch (err) {
                setAsSeries(false);
                setError(t('library.livetv.error', { error: String(err) }));
            }
        }
    };
    const patch = (next: SeriesTimerInput) => setRule((r) => r && { ...r, ...next });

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
            setError(t('library.livetv.error', { error: String(err) }));
        } finally {
            setBusy(false);
        }
    };

    return (
        <Dialog title={props.series ? t('library.livetv.editSeries') : props.timer ? t('library.livetv.editRecording') : t('library.livetv.record')} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <form class="grid gap-3" onSubmit={save}>
                <p class="text-sm text-muted">{existing()?.Name ?? props.program?.Name}</p>
                {props.program?.IsSeries && !existing() && <CheckField label={t('library.livetv.recordSeries')} checked={asSeries()} onChange={loadRule} />}
                <label class="grid gap-1 text-sm">
                    {t('library.livetv.preMargin')}
                    <input type="number" min="0" data-nav value={pre()} onInput={(e) => setPre(Number(e.currentTarget.value))} />
                </label>
                <label class="grid gap-1 text-sm">
                    {t('library.livetv.postMargin')}
                    <input type="number" min="0" data-nav value={post()} onInput={(e) => setPost(Number(e.currentTarget.value))} />
                </label>
                <Show when={isSeries() ? rule() : undefined}>
                    {(r) => (
                        <>
                            <CheckField label={t('library.livetv.newEpisodesOnly')} checked={r().RecordNewOnly ?? false} onChange={(v) => patch({ RecordNewOnly: v })} />
                            <CheckField label={t('library.livetv.skipInLibrary')} checked={r().SkipEpisodesInLibrary ?? false} onChange={(v) => patch({ SkipEpisodesInLibrary: v })} />
                            <CheckField label={t('library.livetv.allChannels')} checked={r().RecordAnyChannel ?? false} onChange={(v) => patch({ RecordAnyChannel: v })} />
                            <CheckField label={t('library.livetv.anyTime')} checked={r().RecordAnyTime ?? false} onChange={(v) => patch({ RecordAnyTime: v })} />
                            <div class="grid grid-cols-4 gap-x-4 gap-y-2">
                                <For each={DAYS}>{([d, label]) => <CheckField label={t(label)} checked={(r().Days ?? []).includes(d)} onChange={(v) => patch({ Days: DAYS.map(([x]) => x).filter((x) => (x === d ? v : rule()?.Days?.includes(x))) })} />}</For>
                            </div>
                            <SelectField label={t('library.livetv.keep')} value={r().KeepUntil ?? ''} options={KEEP.map(([v, l]): [string, string] => [v, t(l)])} onChange={(v) => patch({ KeepUntil: v })} />
                            <label class="grid gap-1 text-sm">
                                {t('library.livetv.maxRecordings')}
                                <input type="number" min="0" data-nav value={r().KeepUpTo ?? 0} onInput={(e) => patch({ KeepUpTo: Number(e.currentTarget.value) })} />
                            </label>
                        </>
                    )}
                </Show>
                <Alert text={error()} />
                <div class="flex flex-wrap justify-end space-x-2">
                    <Show when={existing()}>
                        <button
                            type="button"
                            class="danger"
                            data-nav
                            onClick={() => (props.timer ? cancelTimer(props.timer.Id) : cancelSeriesTimer(props.series!.Id)).then(props.onClose, (err) => setError(t('library.livetv.error', { error: String(err) })))}
                        >
                            {props.series ? t('library.livetv.cancelSeries') : t('library.livetv.cancelRecording')}
                        </button>
                    </Show>
                    <button type="submit" class="primary" data-nav disabled={busy()}>
                        {t('library.livetv.record')}
                    </button>
                </div>
            </form>
        </Dialog>
    );
}
