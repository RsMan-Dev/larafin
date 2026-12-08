import { createResource, createSignal, Show } from 'solid-js';
import { userId } from '../../../lib/api';
import { Extras_localTrailersForUser } from '../../../api/apis/Extras';
import { Recordings_cancelTimer, Recordings_storeSeriesTimer, Recordings_storeTimer, Recordings_timerDefaults, Recordings_timers } from '../../../api/apis/Recordings';
import { loadUser } from '../Preferences/common';
import { isItem, type Entry } from '../../../lib/items';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { instantMix, playIds, shuffle } from './playback';

/** Trailer, shuffle, instant mix and recording buttons, shown by the same rules as the reference page. */
export default function Actions(props: { item: Entry; fail: (e: unknown) => void }) {
    const it = () => props.item;
    const item = () => (isItem(props.item) ? props.item : undefined);
    const run = (fn: () => Promise<unknown>) => () => fn().catch(props.fail);
    const folder = () => item()?.IsFolder || ['MusicAlbum', 'MusicGenre', 'MusicArtist'].includes(it().Type);
    const program = () => it().Type === 'Program';
    const [timer, setTimer] = createSignal<string | null | undefined>(undefined);
    const timerId = () => (timer() === undefined ? (item()?.TimerId ?? null) : timer());
    const [managed] = createResource(
        () => program(),
        (on) => (on ? loadUser().then((u) => !!u.Policy.EnableLiveTvManagement, () => false) : false),
    );

    const trailers = async () => {
        const local = (await Extras_localTrailersForUser({ path: { userId: userId(), itemId: it().Id } })).map((t) => t.Id);
        if (local.length) return playIds(local);
        const remote = item()?.RemoteTrailers?.[0];
        if (remote) window.open(remote.Url, '_blank', 'noopener');
    };
    const record = async () => {
        const id = timerId();
        if (id) {
            await Recordings_cancelTimer({ path: { timerId: id } });
            return setTimer(null);
        }
        const defaults = await Recordings_timerDefaults({ query: { programId: it().Id } });
        await Recordings_storeTimer({ body: defaults });
        const all = await Recordings_timers();
        setTimer(all.Items.find((t) => t.ProgramId === it().Id)?.Id ?? null);
    };
    const recordSeries = async () => {
        const defaults = await Recordings_timerDefaults({ query: { programId: it().Id } });
        await Recordings_storeSeriesTimer({ body: defaults });
    };

    return (
        <>
            <Show when={(item()?.LocalTrailerCount ?? 0) > 0 || item()?.RemoteTrailers?.length}>
                <button type="button" class="icon action" data-nav aria-label={t('item.details.actions.trailer')} onClick={run(trailers)}>
                    <Icon name="movie" />
                </button>
            </Show>
            {!program() && folder() && (
                <button type="button" class="icon action" data-nav aria-label={t('item.details.actions.shuffle')} onClick={run(() => shuffle(it()))}>
                    <Icon name="shuffle" />
                </button>
            )}
            {['Audio', 'MusicAlbum', 'MusicGenre', 'MusicArtist'].includes(it().Type) && (
                <button type="button" class="icon action" data-nav aria-label={t('item.details.actions.instantMix')} onClick={run(() => instantMix(it()))}>
                    <Icon name="explore" />
                </button>
            )}
            <Show when={program() && managed()}>
                <button
                    type="button"
                    class="icon action"
                    data-nav
                    aria-label={timerId() ? t('item.details.actions.cancelRecord') : t('item.details.actions.record')}
                    aria-pressed={!!timerId()}
                    onClick={run(record)}
                >
                    <Icon name={timerId() ? 'cancel' : 'fiber_manual_record'} class={timerId() ? '' : 'text-red-500'} />
                </button>
                <Show when={item()?.IsSeries}>
                    <button type="button" class="icon action" data-nav aria-label={t('item.details.actions.recordSeries')} onClick={run(recordSeries)}>
                        <Icon name="repeat" />
                    </button>
                </Show>
            </Show>
        </>
    );
}
