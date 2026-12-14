import { createMemo, createResource, createSignal, Show } from 'solid-js';
import { applyFilter } from '../../../extensions/slots';
import { userId } from '../../../lib/api';
import { Extras_localTrailersForUser } from '../../../api/apis/Extras';
import { Recordings_cancelTimer, Recordings_storeSeriesTimer, Recordings_storeTimer, Recordings_timerDefaults, Recordings_timers } from '../../../api/apis/Recordings';
import { loadUser } from '../Preferences/common';
import { isItem, type Entry } from '../../../lib/items';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { instantMix, playIds, shuffle } from './playback';

/** What an action of the details' video zone is: `id` names it, `available` says whether it shows, once known, `run` is its press. */
export type ItemAction = { id: string; available: boolean | Promise<boolean>; run: () => unknown };

/** An action's button; an extension may replace the action through the `item.action` filter, matching its `id`. */
function ActionButton(props: { native: ItemAction; item: Entry; icon: string; label: string; fail: (e: unknown) => void }) {
    const action = createMemo(() => applyFilter<ItemAction>('item.action', props.native, props.item));
    const [shown] = createResource(action, (a) => Promise.resolve(a.available).catch(() => false));
    return (
        <Show when={shown()}>
            <button type="button" class="icon action" data-nav aria-label={props.label} onClick={() => Promise.resolve().then(() => action().run()).catch(props.fail)}>
                <Icon name={props.icon} />
            </button>
        </Show>
    );
}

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
            <ActionButton
                native={{ id: 'trailer', available: (item()?.LocalTrailerCount ?? 0) > 0 || !!item()?.RemoteTrailers?.length, run: trailers }}
                item={it()}
                icon="movie"
                label={t('item.details.actions.trailer')}
                fail={props.fail}
            />
            <ActionButton native={{ id: 'shuffle', available: !program() && !!folder(), run: () => shuffle(it()) }} item={it()} icon="shuffle" label={t('item.details.actions.shuffle')} fail={props.fail} />
            <ActionButton
                native={{ id: 'instantMix', available: ['Audio', 'MusicAlbum', 'MusicGenre', 'MusicArtist'].includes(it().Type), run: () => instantMix(it()) }}
                item={it()}
                icon="explore"
                label={t('item.details.actions.instantMix')}
                fail={props.fail}
            />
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
