import { Link } from 'inertia-adapter-solid';
import { Show } from 'solid-js';
import { endsAt, formatRuntime, imageUrl, toggleFavorite, togglePlayed, yearLine } from '../../api';
import type { BaseItem, UserData } from '../../types';
import Icon from '../Icon';

const ROUND = 'focusable grid h-12 w-12 place-items-center rounded-full bg-white/10 text-white';

/** Poster or logo, title, info line, round action buttons, tagline and overview. */
export default function Hero(props: { item: BaseItem; update: (data: UserData) => void; fail: (e: unknown) => void }) {
    const it = () => props.item;
    const art = () => imageUrl(it(), it().Type === 'Episode' ? 'Thumb' : 'Primary', 600);
    const logo = () => imageUrl(it(), 'Logo', 600);
    const act = (fn: (item: BaseItem) => Promise<UserData>) => () => fn(it()).then(props.update, props.fail);
    const started = () => (it().UserData?.PlaybackPositionTicks ?? 0) > 0;
    const ends = () => (it().MediaType === 'Video' ? endsAt(it().RunTimeTicks, it().UserData?.PlaybackPositionTicks) : null);

    return (
        <section class="flex flex-col items-center gap-8 md:flex-row md:items-end md:gap-10">
            <Show when={art()}>
                {(src) => <img src={src()} alt="" loading="lazy" class="w-[60vw] max-w-64 shrink-0 rounded-lg md:w-72" onError={(e) => e.currentTarget.remove()} />}
            </Show>
            <div class="min-w-0 text-center md:text-left">
                <Show when={it().Type === 'Episode'}>
                    <p class="text-muted">
                        <Link href={`/web/items/${it().SeriesId}`} class="focusable rounded" data-nav>{it().SeriesName}</Link>
                        {' > '}
                        <Link href={`/web/items/${it().SeasonId}`} class="focusable rounded" data-nav>{it().SeasonName}</Link>
                    </p>
                </Show>
                <Show when={logo()} fallback={<h1 class="text-4xl font-light md:text-5xl">{it().Name}</h1>}>
                    {(src) => <img src={src()} alt={it().Name} class="mx-auto max-h-32 md:mx-0" />}
                </Show>
                <p class="mt-3 flex flex-wrap items-center justify-center gap-x-4 gap-y-1 text-soft md:justify-start">
                    <span>{yearLine(it())}</span>
                    <Show when={it().RunTimeTicks}>
                        <span>{formatRuntime(it().RunTimeTicks)}</span>
                    </Show>
                    <Show when={it().OfficialRating}>
                        {(r) => <span class="rounded border border-muted px-1.5 text-xs">{r()}</span>}
                    </Show>
                    <Show when={it().CommunityRating}>{(r) => <span>★ {r().toFixed(1)}</span>}</Show>
                    <Show when={it().CriticRating}>{(r) => <span aria-label="Critique">🍅 {Math.round(r())} %</span>}</Show>
                    <Show when={ends()}>{(e) => <span>{e()}</span>}</Show>
                </p>
                <div class="mt-6 flex flex-wrap items-center justify-center gap-3 md:justify-start">
                    <Link href={`/web/items/${it().Id}/play`} class="focusable flex items-center gap-2 rounded-full bg-soft px-6 py-3 font-semibold text-ink" data-nav>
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
                <Show when={it().Taglines?.[0]}>{(t) => <p class="mt-6 italic text-muted">{t()}</p>}</Show>
                <Show when={it().Overview}>{(o) => <p class="mt-4 max-w-3xl text-soft">{o()}</p>}</Show>
            </div>
        </section>
    );
}
