import { Show, createResource, createSignal } from 'solid-js';
import Alert from '../../atoms/Alert';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import RecordingDialog from './RecordingDialog';
import { airing, cancelSeriesTimer, cancelTimer, channels, seriesTimers, span, timerOf, watch } from './data';
import type { Program } from './data';
import { t } from '../../../lib/i18n';

/** A programme's details with its actions: watch the channel, record, cancel the timer or the series. */
export default function ProgramDialog(props: { program: Program; onClose: () => void }) {
    const [names] = createResource(() => channels().then((all) => new Map(all.map((c) => [c.Id, c.Name]))));
    const [options, setOptions] = createSignal(false);
    const [error, setError] = createSignal('');
    const failed = (err: unknown) => setError(t('library.livetv.error', { error: String(err) }));
    const p = () => props.program;
    const timer = () => timerOf(p());
    const rule = () => seriesTimers().find((s) => s.Id === timer()?.SeriesTimerId);
    const genres = () => (p().Genres ?? []).join(', ');

    return <>{options() ? (
        <RecordingDialog program={p()} timer={timer()} series={rule()} onClose={() => setOptions(false)} />
    ) : (
        <Dialog title={[p().Name, p().EpisodeTitle].filter(Boolean).join(' - ')} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>{t('common.close')}</button>}>
            <p class="text-sm text-muted">
                {names()?.get(p().ChannelId ?? '')} - {span(p().StartDate, p().EndDate)}
            </p>
            <Show when={p().Overview}>
                <p class="max-h-60 overflow-y-auto text-sm">{p().Overview}</p>
            </Show>
            <Show when={genres()}>
                <p class="text-sm text-muted">{genres()}</p>
            </Show>
            <Alert text={error()} />
            <div class="flex flex-wrap justify-end space-x-2">
                {airing(p()) && (
                    <button type="button" class="primary" data-nav onClick={() => {
                        const channelId = p().ChannelId;
                        if (channelId) watch(channelId).catch(failed);
                    }}>
                        <Icon name="play_arrow" size={18} />
                        <span>{t('library.livetv.watch')}</span>
                    </button>
                )}
                <Show when={timer()}>
                    <button type="button" class="danger" data-nav onClick={() => cancelTimer(timer()!.Id).then(props.onClose, failed)}>
                        {t('library.livetv.cancelRecording')}
                    </button>
                    <Show when={rule()}>
                        <button type="button" class="danger" data-nav onClick={() => cancelSeriesTimer(rule()!.Id).then(props.onClose, failed)}>
                            {t('library.livetv.cancelSeries')}
                        </button>
                    </Show>
                </Show>
                <button type="button" data-nav onClick={() => setOptions(true)}>
                    <Icon name="fiber_manual_record" size={18} class="text-red-400" />
                    {timer() ? t('library.livetv.recordingOptions') : t('library.livetv.record')}
                </button>
            </div>
        </Dialog>
    )}</>;
}
