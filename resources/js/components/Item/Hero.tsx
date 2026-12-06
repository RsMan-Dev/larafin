import { Link, router } from 'inertia-adapter-solid';
import { createSignal, Show } from 'solid-js';
import { endsAt, formatRuntime, imageUrl, toggleFavorite, togglePlayed, yearLine } from '../../api';
import type { BaseItem, UserData } from '../../types';
import Icon from '../Icon';
import { clock } from '../Player/Osd';
import Actions from './Actions';
import { playHref, playIds, rememberPicks } from './playback';
import { openItemMenu, type Outcome } from '../ItemMenu';
import { downloadUrl } from '../ItemMenu/actions';

const PLAY = 'focusable flex h-[3rem] items-center rounded-full border border-line bg-soft px-[1.6rem] font-semibold text-black';
const TITLE = 'pb-[1.15rem] text-[4rem] leading-tight font-extralight text-white max-md:text-[2.4rem]';

/** Centred title over the backdrop, info line, action buttons, then tagline and overview. */
export default function Hero(props: {
    item: BaseItem;
    backdrop: boolean;
    update: (data: UserData) => void;
    fail: (e: unknown) => void;
    /** After a menu command: reload the item, or leave the page when it was deleted. */
    changed?: (outcome: Outcome) => void;
}) {
    const it = () => props.item;
    const [logoFailed, setLogoFailed] = createSignal(false);
    const [open, setOpen] = createSignal(false);
    const wide = () => it().Type === 'Episode' || it().Type === 'Video';
    const square = () => ['MusicAlbum', 'MusicArtist', 'Audio', 'Playlist'].includes(it().Type);
    const book = () => it().Type === 'Book';
    const logo = () => (logoFailed() ? null : imageUrl(it(), 'Logo', 600));
    const act = (fn: (item: BaseItem) => Promise<UserData>) => () => fn(it()).then(props.update, props.fail);
    // seconds to resume from; folders have no position to resume
    const resume = () => (it().IsFolder ? 0 : (it().UserData?.PlaybackPositionTicks ?? 0) / 1e7);
    // the picked version opens in the player; a plain click on the item's own link stays a link
    const play = (e: MouseEvent, fromStart: boolean) => {
        // a folder or a song has no player page: the controller expands it, songs go to the now-playing bar
        if (it().IsFolder || it().MediaType === 'Audio') return void (e.preventDefault(), playIds([it().Id]));
        rememberPicks(it().Id);
        const href = playHref(it().Id, fromStart);
        if (!fromStart && href === `/web/items/${it().Id}/play`) return;
        e.preventDefault();
        router.visit(href);
    };
    const ends = () =>
        it().MediaType === 'Video' ? endsAt(it().RunTimeTicks, it().UserData?.PlaybackPositionTicks) : null;

    return (
        <section class="relative">
            <div
                class={`flex flex-col items-center text-center ${props.backdrop ? 'pt-[59vh] md:pt-[calc(59vh+2.6rem)]' : 'pt-[7.9rem]'}`}
            >
                {/* without a backdrop Jellyfin shows a wide, square or book item's own image card above the title */}
                <Show when={!props.backdrop && (wide() || square() || book())}>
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
                </Show>
                <Show
                    when={it().Type === 'Episode'}
                    fallback={
                        <Show when={logo()} fallback={<h1 class={TITLE}>{it().Name}</h1>}>
                            {(src) => (
                                <img
                                    src={src()}
                                    alt={it().Name}
                                    class="max-h-[8rem] max-w-[80vw]"
                                    onError={() => setLogoFailed(true)}
                                />
                            )}
                        </Show>
                    }
                >
                    <h1 class={TITLE}>
                        <Link href={`/web/items/${it().SeriesId}`} class="focusable rounded" data-nav>
                            {it().SeriesName}
                        </Link>
                    </h1>
                    <p class="text-[2rem] font-semibold text-soft max-md:text-[1.3rem]">
                        <Link href={`/web/items/${it().SeasonId}`} class="focusable rounded" data-nav>
                            {it().SeasonName}
                        </Link>
                        {` - ${it().IndexNumber != null ? `${it().IndexNumber}. ` : ''}${it().Name}`}
                    </p>
                </Show>
                <Show when={it().OriginalTitle && it().OriginalTitle !== it().Name}>
                    <p class="text-muted">{it().OriginalTitle}</p>
                </Show>
                <p class="mt-3 flex flex-wrap items-center justify-center -ml-[0.5rem] *:ml-[0.5rem] text-soft">
                    <span>
                        {it().Type === 'Episode' && it().PremiereDate
                            ? new Date(it().PremiereDate!).toLocaleDateString('fr-FR')
                            : yearLine(it())}
                    </span>
                    <Show when={it().RunTimeTicks}>
                        <span>{formatRuntime(it().RunTimeTicks)}</span>
                    </Show>
                    <Show when={it().OfficialRating}>
                        {(r) => (
                            <span class="rounded-[0.375rem] border border-line px-[0.4rem] text-[0.75rem] font-semibold">
                                {r()}
                            </span>
                        )}
                    </Show>
                    <Show when={it().CommunityRating}>
                        {(r) => (
                            <span class="flex items-center">
                                <Icon name="star" size={18} class="mr-1 text-[#f2b01e]" />
                                {r().toFixed(1)}
                            </span>
                        )}
                    </Show>
                    <Show when={it().CriticRating}>
                        {(r) => <span aria-label="Critique">🍅 {Math.round(r())} %</span>}
                    </Show>
                    <Show when={ends()}>{(e) => <span>{e()}</span>}</Show>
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
                        {resume() > 0 ? `Reprendre à ${clock(resume())}` : 'Lire'}
                    </Link>
                    <Show when={resume() > 0}>
                        {/* data-ticks 0 keeps the TV app's play link starting from the beginning too */}
                        <Link
                            href={`/web/items/${it().Id}/play`}
                            data-ticks={0}
                            data-media={it().MediaType}
                            class={`${PLAY} ml-3`}
                            data-nav
                            onClick={(e) => play(e, true)}
                        >
                            <Icon name="replay" class="mr-2" />
                            Depuis le début
                        </Link>
                    </Show>
                    <Actions item={it()} fail={props.fail} />
                    {/* Jellyfin promotes a book's download from the menu to the page */}
                    <Show when={book() && it().CanDownload}>
                        <a class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]" data-nav aria-label="Télécharger" href={downloadUrl(it().Id)} download="">
                            <Icon name="file_download" />
                        </a>
                    </Show>
                    <button
                        type="button"
                        class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]"
                        data-nav
                        aria-label="Vu"
                        aria-pressed={!!it().UserData?.Played}
                        onClick={act(togglePlayed)}
                    >
                        <Icon name="check" />
                    </button>
                    <button
                        type="button"
                        class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]"
                        data-nav
                        aria-label="Favori"
                        aria-pressed={!!it().UserData?.IsFavorite}
                        onClick={act(toggleFavorite)}
                    >
                        <Icon name={it().UserData?.IsFavorite ? 'favorite' : 'favorite_border'} />
                    </button>
                    <button
                        type="button"
                        class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]"
                        data-nav
                        aria-label="Plus d'options"
                        onClick={() => void openItemMenu(it()).then(props.changed, props.fail)}
                    >
                        <Icon name="more_vert" />
                    </button>
                </div>
            </div>
            <Show when={it().Taglines?.[0]}>{(t) => <p class="mt-8 italic text-muted">{t()}</p>}</Show>
            <Show when={it().Overview}>
                {(o) => (
                    <div class="mt-8 flex items-end space-x-2">
                        <p class={`flex-1 text-muted ${open() ? '' : 'line-clamp-2'}`}>{o()}</p>
                        <button
                            type="button"
                            class="btn icon m-[0.5rem] h-[2.95rem] w-[2.95rem]"
                            data-nav
                            aria-label={open() ? 'Réduire' : 'Développer'}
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
