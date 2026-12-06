import { createResource, createSignal, Show } from 'solid-js';
import { api, userId } from '../../api';
import { loadUser } from '../Preferences/common';
import type { BaseItem } from '../../types';
import Icon from '../Icon';
import { instantMix, playIds, shuffle } from './playback';

/** Trailer, shuffle, instant mix and recording buttons, shown by the same rules as the reference page. */
export default function Actions(props: { item: BaseItem; fail: (e: unknown) => void }) {
    const it = () => props.item;
    const run = (fn: () => Promise<unknown>) => () => fn().catch(props.fail);
    const music = () => ['Audio', 'MusicAlbum', 'MusicGenre', 'MusicArtist'].includes(it().Type);
    const folder = () => it().IsFolder || ['MusicAlbum', 'MusicGenre', 'MusicArtist'].includes(it().Type);
    const program = () => it().Type === 'Program';
    const [timer, setTimer] = createSignal<string | null | undefined>(undefined);
    const timerId = () => (timer() === undefined ? ((it().TimerId as string | undefined) ?? null) : timer());
    const [managed] = createResource(
        () => program(),
        (on) => (on ? loadUser().then((u) => !!u.Policy.EnableLiveTvManagement, () => false) : false),
    );

    const trailers = async () => {
        const local = (await api<BaseItem[]>(`/Users/${userId()}/Items/${it().Id}/LocalTrailers`)).map((t) => t.Id);
        if (local.length) return playIds(local);
        const remote = it().RemoteTrailers?.[0];
        if (remote) window.open(remote.Url, '_blank', 'noopener');
    };
    const record = async () => {
        if (timerId()) {
            await api(`/LiveTv/Timers/${timerId()}`, { method: 'DELETE' });
            return setTimer(null);
        }
        const defaults = await api<Record<string, unknown>>('/LiveTv/Timers/Defaults', { query: { programId: it().Id } });
        await api('/LiveTv/Timers', { method: 'POST', body: defaults });
        const all = await api<{ Items: { Id: string; ProgramId?: string }[] }>('/LiveTv/Timers');
        setTimer(all.Items.find((t) => t.ProgramId === it().Id)?.Id ?? null);
    };
    const recordSeries = async () => {
        const defaults = await api<Record<string, unknown>>('/LiveTv/Timers/Defaults', { query: { programId: it().Id } });
        await api('/LiveTv/SeriesTimers', { method: 'POST', body: defaults });
    };

    return (
        <>
            <Show when={(it().LocalTrailerCount ?? 0) > 0 || it().RemoteTrailers?.length}>
                <button type="button" class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]" data-nav aria-label="Bande-annonce" onClick={run(trailers)}>
                    <Icon name="movie" />
                </button>
            </Show>
            <Show when={!program() && folder()}>
                <button type="button" class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]" data-nav aria-label="Mélanger" onClick={run(() => shuffle(it()))}>
                    <Icon name="shuffle" />
                </button>
            </Show>
            <Show when={music()}>
                <button type="button" class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]" data-nav aria-label="Mix instantané" onClick={run(() => instantMix(it()))}>
                    <Icon name="explore" />
                </button>
            </Show>
            <Show when={program() && managed()}>
                <button
                    type="button"
                    class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]"
                    data-nav
                    aria-label={timerId() ? 'Annuler l’enregistrement' : 'Enregistrer'}
                    aria-pressed={!!timerId()}
                    onClick={run(record)}
                >
                    <Icon name={timerId() ? 'cancel' : 'fiber_manual_record'} class={timerId() ? '' : 'text-red-500'} />
                </button>
                <Show when={it().IsSeries}>
                    <button type="button" class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]" data-nav aria-label="Enregistrer la série" onClick={run(recordSeries)}>
                        <Icon name="repeat" />
                    </button>
                </Show>
            </Show>
        </>
    );
}
