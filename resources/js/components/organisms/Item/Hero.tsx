import { Link, router } from '../../../lib/inertia';
import { makeEventListener } from '@solid-primitives/event-listener';
import { createEffect, createSignal, on, Show } from 'solid-js';
import { downloadUrl, endsAt, formatRuntime, imageUrl, isItem, toggleFavorite, togglePlayed, yearLine, type Entry } from '../../../lib/items';
import type { UserDataResource } from '../../../api/types.gen';
import Icon from '../../atoms/Icon';
import { clock } from '../../../lib/time';
import { t, date } from '../../../lib/i18n';
import Actions from './Actions';
import { playHref, playIds, rememberPicks } from './playback';
import type { Outcome } from '../ItemMenu';
import { openItemMenu } from '../ItemMenu/open';
import Slot from '../../../extensions/Slot';
import '../../../platform/playLink';
import tomatoFresh from '../../../../images/fresh.svg';
import tomatoRotten from '../../../../images/rotten.svg';

const PLAY = 'focusable flex h-12 items-center rounded-full border border-line bg-soft px-6.5 font-semibold text-black';
const TITLE = 'pb-4.5 text-6xl leading-tight font-extralight text-white max-md:text-4xl';
// Fields that only some entry kinds declare; the others have none.
const isFolder = (e: Entry) => ('IsFolder' in e ? e.IsFolder : false);
const canDownload = (e: Entry) => ('CanDownload' in e ? e.CanDownload : false);
const taglines = (e: Entry): unknown[] | null | undefined => ('Taglines' in e ? e.Taglines : undefined);

/** Centred title over the backdrop, info line, action buttons, then tagline and overview. */
export default function Hero(props: {
    item: Entry;
    backdrop: boolean;
    update: (data: UserDataResource) => void;
    fail: (e: unknown) => void;
    /** After a menu command: reload the item, or leave the page when it was deleted. */
    changed?: (outcome: Outcome) => void;
}) {
    const it = () => props.item;
    // The item-only fields: a person, a name or a view never carries them.
    const item = () => (isItem(props.item) ? props.item : undefined);
    // The logo that failed to load, so another item's logo is tried again.
    const [logoFailed, setLogoFailed] = createSignal<string | null>(null);
    const [open, setOpen] = createSignal(false);
    const [clipped, setClipped] = createSignal(false);
    let overview: HTMLSpanElement | undefined;
    // The link shows only when the two clamped lines hide part of the text.
    const measure = () => overview && !open() && setClipped(overview.scrollHeight > overview.clientHeight + 1);
    createEffect(on(() => item()?.Overview, () => queueMicrotask(measure)));
    makeEventListener(window, 'resize', measure);
    const wide = () => it().Type === 'Episode' || it().Type === 'Video';
    const square = () => ['MusicAlbum', 'MusicArtist', 'Audio', 'Playlist'].includes(it().Type);
    const book = () => it().Type === 'Book';
    const act = (fn: (item: Entry) => Promise<UserDataResource>) => () => fn(it()).then(props.update, props.fail);
    // seconds to resume from; folders have no position to resume
    const resume = () => (isFolder(it()) ? 0 : (it().UserData?.PlaybackPositionTicks ?? 0) / 1e7);
    // the picked version opens in the player; a plain click on the item's own link stays a link
    const play = (e: MouseEvent, fromStart: boolean) => {
        // a folder or a song has no player page: the controller expands it, songs go to the now-playing bar
        if (isFolder(it()) || it().MediaType === 'Audio') return void (e.preventDefault(), playIds([it().Id]));
        rememberPicks(it().Id);
        const href = playHref(it().Id, fromStart);
        if (!fromStart && href === `/web/items/${it().Id}/play`) return;
        e.preventDefault();
        router.visit(href);
    };

    return (
        <section class="relative">
            <div
                class={`flex flex-col items-center text-center ${props.backdrop ? 'pt-[59vh] md:pt-[calc(59vh+2.6rem)]' : 'pt-31.5'}`}
            >
                {/* without a backdrop Jellyfin shows a wide, square or book item's own image card above the title */}
                {!props.backdrop && (wide() || square() || book()) && (
                    <div
                        class={`card-frame relative mb-2 grid max-w-[90vw] place-items-center overflow-hidden rounded-2xl border border-edge ${square() ? 'h-52.5 w-52.5 max-md:h-31 max-md:w-31' : book() ? 'h-52.5 w-35 max-md:h-31 max-md:w-21' : 'h-52.5 w-93 max-md:h-31 max-md:w-52.5'}`}
                    >
                        <Icon name={square() ? 'album' : book() ? 'book' : 'tv'} size={64} class="text-white/15" />
                        <Show when={imageUrl(it(), 'Primary', 600)}>
                            {(src) => (
                                <img
                                    src={src()}
                                    alt=""
                                    class="absolute inset-0 h-full w-full object-cover"
                                    decoding="async"
                                    onError={(e) => e.currentTarget.remove()}
                                />
                            )}
                        </Show>
                    </div>
                )}
                {/* One header for a series, its seasons and episodes: the series' logo, else its name, linked from a season or an
                    episode, which add their own line under it. */}
                {(() => {
                    const series = (it().Type === 'Episode' || it().Type === 'Season') && item()?.SeriesId ? item() : undefined;
                    const name = () => (series ? series.SeriesName : it().Name) ?? '';
                    const head = (
                        <Show when={((url) => (url === logoFailed() ? null : url))(imageUrl(it(), 'Logo', 600))} fallback={<h1 class={TITLE}>{name()}</h1>}>
                            {(src) => <img src={src()} alt={name()} class="max-h-32 max-w-[80vw]" onError={() => setLogoFailed(src())} />}
                        </Show>
                    );
                    if (!series) return head;
                    return (
                        <>
                            <Link href={`/web/items/${series.SeriesId}`} class="focusable inline-block rounded" data-nav>
                                {head}
                            </Link>
                            <p class="text-3xl font-semibold text-soft max-md:text-xl">
                                {it().Type === 'Season' ? (
                                    it().Name
                                ) : (
                                    <>
                                        <Link href={`/web/items/${series.SeasonId}`} class="focusable rounded" data-nav>
                                            {series.SeasonName}
                                        </Link>
                                        {` - ${series.IndexNumber != null ? `${series.IndexNumber}. ` : ''}${it().Name}`}
                                    </>
                                )}
                            </p>
                        </>
                    );
                })()}
                <Show when={item()?.OriginalTitle && item()?.OriginalTitle !== it().Name}>
                    <p class="text-muted">{item()?.OriginalTitle}</p>
                </Show>
                <p class="mt-3 flex flex-wrap items-center justify-center -ml-2 *:ml-2 text-soft">
                    <span>
                        {it().Type === 'Episode' && item()?.PremiereDate
                            ? date(item()?.PremiereDate ?? '')
                            : yearLine(it())}
                    </span>
                    <Show when={item()?.RunTimeTicks}>
                        <span>{formatRuntime(item()?.RunTimeTicks)}</span>
                    </Show>
                    <Show when={item()?.OfficialRating}>
                        {(r) => (
                            <span class="rounded-md border border-line px-1.5 text-xs font-semibold">
                                {r()}
                            </span>
                        )}
                    </Show>
                    <Show when={item()?.CommunityRating}>
                        {(r) => (
                            <span class="flex items-center">
                                <Icon name="star" size={18} class="mr-1 text-[#f2b01e]" />
                                {r().toFixed(1)}
                            </span>
                        )}
                    </Show>
                    <Show when={item()?.CriticRating}>
                        {(r) => (
                            <span class="flex items-center" aria-label={t('item.details.hero.critics')}>
                                <img src={r() >= 60 ? tomatoFresh : tomatoRotten} alt="" class="mr-1 h-4.5 w-4.5" />
                                {Math.round(r())} %
                            </span>
                        )}
                    </Show>
                    <Show when={it().MediaType === 'Video' ? endsAt(item()?.RunTimeTicks, it().UserData?.PlaybackPositionTicks) : null}>{(e) => <span>{e()}</span>}</Show>
                </p>
                <div class="mt-6 flex flex-wrap items-center justify-center">
                    <Link
                        href={`/web/items/${it().Id}/play`}
                        data-ticks={it().UserData?.PlaybackPositionTicks}
                        data-media={it().MediaType}
                        class={PLAY}
                        data-nav
                        data-autofocus
                        onClick={(e) => play(e, false)}
                    >
                        <Icon name="play_arrow" class="mr-2" />
                        {resume() > 0 ? t('item.details.hero.resumeAt', { time: clock(resume()) }) : t('common.play')}
                    </Link>
                    {resume() > 0 && (
                        /* data-ticks 0 keeps the TV app's play link starting from the beginning too */
                        <Link
                            href={`/web/items/${it().Id}/play`}
                            data-ticks={0}
                            data-media={it().MediaType}
                            class={`${PLAY} ml-3`}
                            data-nav
                            onClick={(e) => play(e, true)}
                        >
                            <Icon name="replay" class="mr-2" />
                            {t('item.details.hero.fromStart')}
                        </Link>
                    )}
                    <Actions item={it()} fail={props.fail} />
                    {/* Jellyfin promotes a book's download from the menu to the page */}
                    {book() && canDownload(it()) && (
                        <a class="btn icon action" data-nav aria-label={t('item.details.hero.download')} href={downloadUrl(it().Id)} download="">
                            <Icon name="file_download" />
                        </a>
                    )}
                    <button
                        type="button"
                        class="icon action"
                        data-nav
                        aria-label={t('item.details.hero.played')}
                        aria-pressed={!!it().UserData?.Played}
                        onClick={act(togglePlayed)}
                    >
                        <Icon name="check" />
                    </button>
                    <button
                        type="button"
                        class="icon action"
                        data-nav
                        aria-label={t('item.details.hero.favorite')}
                        aria-pressed={!!it().UserData?.IsFavorite}
                        onClick={act(toggleFavorite)}
                    >
                        <Icon name={it().UserData?.IsFavorite ? 'favorite' : 'favorite_border'} />
                    </button>
                    <button
                        type="button"
                        class="icon action"
                        data-nav
                        aria-label={t('item.details.hero.moreOptions')}
                        onClick={() => void openItemMenu(it()).then(props.changed, props.fail)}
                    >
                        <Icon name="more_vert" />
                    </button>
                    <Slot name="item.actions" ctx={it()} />
                </div>
            </div>
            <Show when={taglines(it())?.[0]}>{(t) => <p class="mt-8 italic text-muted">{String(t())}</p>}</Show>
            <Show when={item()?.Overview}>
                {(o) => (
                    <p class="mt-8 text-muted">
                        <span ref={overview} class={open() ? 'mr-2' : 'line-clamp-2'}>{o()}</span>
                        <Show when={open() || clipped()}>
                            <button type="button" class="bare font-semibold text-white hover:underline" data-nav aria-expanded={open()} onClick={() => setOpen(!open())}>
                                {open() ? t('item.details.hero.collapse') : t('item.details.hero.expand')}
                            </button>
                        </Show>
                    </p>
                )}
            </Show>
        </section>
    );
}
