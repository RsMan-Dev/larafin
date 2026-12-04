import { Link } from 'inertia-adapter-solid';
import { createSignal, Show } from 'solid-js';
import { endsAt, formatRuntime, imageUrl, toggleFavorite, togglePlayed, yearLine } from '../../api';
import type { BaseItem, UserData } from '../../types';
import Icon from '../Icon';

const ROUND = 'focusable m-[0.5rem] grid h-[2.95rem] w-[2.95rem] place-items-center rounded-full text-soft hover:bg-white/10';
const TITLE = 'pb-[1.15rem] text-[4rem] leading-tight font-extralight text-white max-md:text-[2.4rem]';

/** Centred title over the backdrop, info line, action buttons, then tagline and overview. */
export default function Hero(props: { item: BaseItem; update: (data: UserData) => void; fail: (e: unknown) => void }) {
    const it = () => props.item;
    const [logoFailed, setLogoFailed] = createSignal(false);
    const logo = () => (logoFailed() ? null : imageUrl(it(), 'Logo', 600));
    const act = (fn: (item: BaseItem) => Promise<UserData>) => () => fn(it()).then(props.update, props.fail);
    const started = () => (it().UserData?.PlaybackPositionTicks ?? 0) > 0;
    const ends = () => (it().MediaType === 'Video' ? endsAt(it().RunTimeTicks, it().UserData?.PlaybackPositionTicks) : null);

    return (
        <section class="relative">
            <div class="flex min-h-[59vh] flex-col items-center justify-end text-center">
                <Show
                    when={it().Type === 'Episode'}
                    fallback={
                        <Show when={logo()} fallback={<h1 class={TITLE}>{it().Name}</h1>}>
                            {(src) => <img src={src()} alt={it().Name} class="max-h-[8rem] max-w-[80vw]" onError={() => setLogoFailed(true)} />}
                        </Show>
                    }
                >
                    <h1 class={TITLE}>
                        <Link href={`/web/items/${it().SeriesId}`} class="focusable rounded" data-nav>{it().SeriesName}</Link>
                    </h1>
                    <p class="text-[2rem] font-semibold text-soft">
                        <Link href={`/web/items/${it().SeasonId}`} class="focusable rounded" data-nav>{it().SeasonName}</Link>
                        {` - ${it().IndexNumber != null ? `${it().IndexNumber}. ` : ''}${it().Name}`}
                    </p>
                </Show>
                <Show when={it().OriginalTitle && it().OriginalTitle !== it().Name}>
                    <p class="text-muted">{it().OriginalTitle}</p>
                </Show>
                <p class="mt-3 flex flex-wrap items-center justify-center gap-x-[0.5rem] text-soft">
                    <span>{yearLine(it())}</span>
                    <Show when={it().RunTimeTicks}>
                        <span>{formatRuntime(it().RunTimeTicks)}</span>
                    </Show>
                    <Show when={it().OfficialRating}>
                        {(r) => <span class="rounded-[0.375rem] border border-line px-[0.4rem] text-[0.75rem] font-semibold">{r()}</span>}
                    </Show>
                    <Show when={it().CommunityRating}>
                        {(r) => (
                            <span class="flex items-center gap-1">
                                <Icon name="star" size={18} class="text-[#f2b01e]" />
                                {r().toFixed(1)}
                            </span>
                        )}
                    </Show>
                    <Show when={it().CriticRating}>{(r) => <span aria-label="Critique">🍅 {Math.round(r())} %</span>}</Show>
                    <Show when={ends()}>{(e) => <span>{e()}</span>}</Show>
                </p>
                <div class="mt-6 flex flex-wrap items-center justify-center">
                    <Link
                        href={`/web/items/${it().Id}/play`}
                        class="focusable flex h-[3rem] items-center gap-2 rounded-full border border-line bg-soft px-[1.6rem] font-semibold text-black"
                        data-nav
                    >
                        <Icon name="play_arrow" />
                        {started() ? 'Reprendre' : 'Lire'}
                    </Link>
                    <Show when={it().RemoteTrailers?.[0]}>
                        {(t) => (
                            <button type="button" class={ROUND} data-nav aria-label="Bande-annonce" onClick={() => window.open(t().Url, '_blank', 'noopener')}>
                                <Icon name="movie" />
                            </button>
                        )}
                    </Show>
                    <button type="button" class={ROUND} data-nav aria-label="Vu" aria-pressed={!!it().UserData?.Played} onClick={act(togglePlayed)}>
                        <Icon name="check" />
                    </button>
                    <button type="button" class={ROUND} data-nav aria-label="Favori" aria-pressed={!!it().UserData?.IsFavorite} onClick={act(toggleFavorite)}>
                        <Icon name={it().UserData?.IsFavorite ? 'favorite' : 'favorite_border'} />
                    </button>
                    <button type="button" class={ROUND} data-nav aria-label="Plus d'options" onClick={() => navigator.clipboard.writeText(location.href).catch(props.fail)}>
                        <Icon name="more_vert" />
                    </button>
                </div>
            </div>
            <Show when={it().Taglines?.[0]}>{(t) => <p class="mt-8 italic text-muted">{t()}</p>}</Show>
            <Show when={it().Overview}>{(o) => <p class="mt-8 text-muted">{o()}</p>}</Show>
        </section>
    );
}
