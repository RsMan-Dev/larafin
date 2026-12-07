import { Show, createResource, createSignal } from 'solid-js';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import RecordingDialog from './RecordingDialog';
import { airing, cancelSeriesTimer, cancelTimer, channels, seriesTimers, span, timerOf, watch } from './data';
import type { Program } from './data';

/** A programme's details with its actions: watch the channel, record, cancel the timer or the series. */
export default function ProgramDialog(props: { program: Program; onClose: () => void }) {
    const [names] = createResource(() => channels().then((all) => new Map(all.map((c) => [c.Id, c.Name]))));
    const [options, setOptions] = createSignal(false);
    const p = () => props.program;
    const timer = () => timerOf(p());
    const rule = () => seriesTimers().find((s) => s.Id === timer()?.SeriesTimerId);
    const title = () => [p().Name, p().EpisodeTitle].filter(Boolean).join(' - ');
    const genres = () => (p().Genres ?? []).join(', ');

    return (
        <Show
            when={!options()}
            fallback={<RecordingDialog program={p()} timer={timer()} series={rule()} onClose={() => setOptions(false)} />}
        >
            <Dialog title={title()} onClose={props.onClose} footer={<button type="button" data-nav onClick={props.onClose}>Fermer</button>}>
                <p class="text-sm text-muted">
                    {names()?.get(p().ChannelId ?? '')} - {span(p().StartDate, p().EndDate)}
                </p>
                <Show when={p().Overview}>
                    <p class="max-h-60 overflow-y-auto text-sm">{p().Overview}</p>
                </Show>
                <Show when={genres()}>
                    <p class="text-sm text-muted">{genres()}</p>
                </Show>
                <div class="flex flex-wrap justify-end space-x-2">
                    <Show when={airing(p())}>
                        <button type="button" class="primary" data-nav onClick={() => {
                            const channelId = p().ChannelId;
                            if (channelId) void watch(channelId);
                        }}>
                            <Icon name="play_arrow" size={18} />
                            Regarder
                        </button>
                    </Show>
                    <Show when={timer()}>
                        <button type="button" class="danger" data-nav onClick={() => cancelTimer(timer()!.Id).then(props.onClose)}>
                            Annuler l'enregistrement
                        </button>
                        <Show when={rule()}>
                            <button type="button" class="danger" data-nav onClick={() => cancelSeriesTimer(rule()!.Id).then(props.onClose)}>
                                Annuler la série
                            </button>
                        </Show>
                    </Show>
                    <button type="button" data-nav onClick={() => setOptions(true)}>
                        <Icon name="fiber_manual_record" size={18} class="text-red-400" />
                        {timer() ? 'Options d\'enregistrement' : 'Enregistrer'}
                    </button>
                </div>
            </Dialog>
        </Show>
    );
}
