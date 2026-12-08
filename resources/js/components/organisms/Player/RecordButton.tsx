import { Show, createEffect, createResource, createSignal } from 'solid-js';
import { Recordings_storeTimer } from '../../../api/apis/Recordings';
import { cancelTimer, defaults, refresh, timerOf } from '../LiveTv/data';
import { loadUser } from '../Preferences/common';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';

/** Records or cancels the timer of a programme on the playing channel; shown to the users allowed to manage Live TV. */
export default function RecordButton(props: { programId: string }) {
    const [managed] = createResource(() => loadUser().then((u) => !!u.Policy.EnableLiveTvManagement, () => false));
    const [error, setError] = createSignal('');
    const booked = () => timerOf({ Id: props.programId });

    // Timers are only listed for the users allowed to manage them.
    createEffect(() => {
        if (managed()) void refresh();
    });

    const toggle = async () => {
        setError('');
        try {
            const timer = booked();
            if (timer) {
                await cancelTimer(timer.Id);
            } else {
                const d = await defaults(props.programId);
                await Recordings_storeTimer({
                    body: {
                        ChannelId: d.ChannelId,
                        ProgramId: props.programId,
                        StartDate: d.StartDate,
                        EndDate: d.EndDate,
                        PrePaddingSeconds: d.PrePaddingSeconds,
                        PostPaddingSeconds: d.PostPaddingSeconds,
                    },
                });
                await refresh();
            }
        } catch (err) {
            const forbidden = err instanceof Error && err.message.startsWith('403');
            setError(forbidden ? t('player.record.forbidden') : t('player.record.error', { message: String(err) }));
        }
    };

    return (
        <>
            {
        managed() && (
            <>
                <button
                    type="button"
                    data-nav
                    class="bare focusable flex h-12 shrink-0 items-center rounded-full px-3 hover:bg-white/10 max-sm:h-10"
                    aria-label={booked() ? t('player.record.cancel') : t('player.record.record')}
                    onClick={() => void toggle()}
                >
                    <Icon name="fiber_manual_record" class="text-red-400" />
                    <Show when={booked()}>
                        <Icon name="stop" class="text-red-400" />
                    </Show>
                </button>
                <Show when={error()}>
                    <span role="alert" class="ml-2 text-xs text-red-400">{error()}</span>
                </Show>
            </>
        )
            }
        </>
    );
}
