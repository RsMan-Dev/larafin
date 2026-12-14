import { Link, router } from '../../../lib/inertia';
import { createSignal, Show } from 'solid-js';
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

const PLAY = 'focusable flex h-[3rem] items-center rounded-full border border-line bg-soft px-[1.6rem] font-semibold text-black';
const TITLE = 'pb-[1.15rem] text-[4rem] leading-tight font-extralight text-white max-md:text-[2.4rem]';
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
    const [logoFailed, setLogoFailed] = createSignal(false);
    const [open, setOpen] = createSignal(false);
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
                class={`flex flex-col items-center text-center ${props.backdrop ? 'pt-[59vh] md:pt-[calc(59vh+2.6rem)]' : 'pt-[7.9rem]'}`}
            >
                {/* without a backdrop Jellyfin shows a wide, square or book item's own image card above the title */}
                {!props.backdrop && (wide() || square() || book()) && (
                    <div
                        class={`card-frame relative mb-[0.5rem] grid max-w-[90vw] place-items-center overflow-hidden rounded-2xl border border-edge ${square() ? 'h-[13.1rem] w-[13.1rem] max-md:h-[7.75rem] max-md:w-[7.75rem]' : book() ? 'h-[13.1rem] w-[8.75rem] max-md:h-[7.75rem] max-md:w-[5.2rem]' : 'h-[13.1rem] w-[23.3rem] max-md:h-[7.75rem] max-md:w-[13.1rem]'}`}
                    >
                        <Icon name={square() ? 'album' : book() ? 'book' : 'tv'} size={64} class="text-white/15" />
                        <Show when={imageUrl(it(), 'Primary', 600)}>
                            {(src) => (
                                <img
                                    src={src()}
                                    alt=""
                                    class="absolute inset-0 h-full w-full object-cover"
                                    onError={(e) => e.currentTarget.remove()}
                                />
                            )}
                        </Show>
                    </div>
                )}
                {it().Type === 'Episode' ? (
                    <>
                        <h1 class={TITLE}>
                            <Link href={`/web/items/${item()?.SeriesId}`} class="focusable rounded" data-nav>
                                {item()?.SeriesName}
                            </Link>
                        </h1>
                        <p class="text-[2rem] font-semibold text-soft max-md:text-[1.3rem]">
                            <Link href={`/web/items/${item()?.SeasonId}`} class="focusable rounded" data-nav>
                                {item()?.SeasonName}
                            </Link>
                            {` - ${item()?.IndexNumber != null ? `${item()?.IndexNumber}. ` : ''}${it().Name}`}
                        </p>
                    </>
                ) : (
                    <Show when={logoFailed() ? null : imageUrl(it(), 'Logo', 600)} fallback={<h1 class={TITLE}>{it().Name}</h1>}>
                        {(src) => (
                            <img
                                src={src()}
                                alt={it().Name}
                                class="max-h-[8rem] max-w-[80vw]"
                                onError={() => setLogoFailed(true)}
                            />
                        )}
                    </Show>
                )}
                <Show when={item()?.OriginalTitle && item()?.OriginalTitle !== it().Name}>
                    <p class="text-muted">{item()?.OriginalTitle}</p>
                </Show>
                <p class="mt-3 flex flex-wrap items-center justify-center -ml-[0.5rem] *:ml-[0.5rem] text-soft">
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
                            <span class="rounded-[0.375rem] border border-line px-[0.4rem] text-[0.75rem] font-semibold">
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
                        {(r) => <span aria-label={t('item.details.hero.critics')}>🍅 {Math.round(r())} %</span>}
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
                    <div class="mt-8 flex items-end space-x-2">
                        <p class={`flex-1 text-muted ${open() ? '' : 'line-clamp-2'}`}>{o()}</p>
                        <button
                            type="button"
                            class="icon action"
                            data-nav
                            aria-label={open() ? t('item.details.hero.collapse') : t('item.details.hero.expand')}
                            aria-expanded={open()}
                            onClick={() => setOpen(!open())}
                        >
                            <Icon name={open() ? 'expand_less' : 'expand_more'} />
                        </button>
                    </div>
                )}
            </Show>
        </section>
    );
}
