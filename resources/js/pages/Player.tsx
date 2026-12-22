import { makeEventListener } from '@solid-primitives/event-listener';
import { debounce } from '@solid-primitives/scheduled';
import { makeTimer } from '@solid-primitives/timer';
import { router } from '../lib/inertia';
import { Show, createEffect, createMemo, createResource, createSignal, lazy, on, onCleanup, onMount } from 'solid-js';
import { authToken, userId } from '../lib/api';
import { Items_showForUser } from '../api/apis/Items';
import { LiveTv_channel } from '../api/apis/LiveTv';
import { Users_me } from '../api/apis/Users';
import { endsAt, isItem, yearLine } from '../lib/items';
import { player } from '../player/controller';
import { cueCss, customPrefs, loadSegments, maxBitrate, segmentAction, setLocalPref } from '../player/prefs';
import { isTv } from '../hooks/appearance';
import { pickTrick } from '../components/organisms/Player/Trickplay';
import type { TrickSource } from '../components/organisms/Player/Trickplay';
import { localPref } from '../lib/prefs';
import { t } from '../lib/i18n';
import type { Segment } from '../player/prefs';
import { connectRemote } from '../player/remote';
import Popup, { label } from '../components/organisms/Player/popup';
import { keyHandler, neighbourSpeed, ratioKeys } from '../player/keys';
import type { KeyActions } from '../player/keys';
import { createStream } from '../player/stream';
import { bandwidth, measure } from '../player/bitrate';
import Osd, { clamp } from '../components/organisms/Player/Osd';
import type { MenuName } from '../components/organisms/Player/Osd';
import Menu, { focusOpener } from '../components/organisms/Player/Menu';
import RecordButton from '../components/organisms/Player/RecordButton';
import { createAirPlayRoute } from '../player/airplay';
import { googleCast, preloadCast } from '../player/cast';
import { createProtocolRoute } from '../player/protocols';
const Stats = lazy(() => import('../components/organisms/Player/Stats'));
const SubtitleSync = lazy(() => import('../components/organisms/Player/SubtitleSync'));
import { OFFSET_STEP, offsetAt, shiftCues } from '../player/offset';
import { createSubs, kindOf } from '../player/subtitles';
import type { Attachment } from '../player/subtitles';
import { ASPECTS, applyAspect, qualityOptions, REPEATS } from '../player/settings';
import { chaptersOf, nextChapterStart, previousChapterStart } from '../player/chapters';
import { carryTracks, pickedTracks, playIntros, queuedAfter, queuedBefore, rankStream, takeCarry, takeIntros } from '../platform/playLink';
import { Browse_introsForUser } from '../api/apis/Browse';
import { watchMouseIdle } from '../hooks/mouseIdle';
import { Playback_progress, Playback_start, Playback_stopped } from '../api/apis/Playback';
import type { Channel, Detail, Item } from '../api/types.gen';
import Slot from '../extensions/Slot';

type PlayerProps = {
    item: { Id: string; Name: string };
    stream: string;
    position_seconds: number;
    next: string | null;
    previous: string | null;
    live?: boolean;
    // the version picked on the item page; progress stays on the item
    source?: string;
};

const TICKS_PER_SECOND = 10_000_000;
const HIDE_AFTER_MS = 3000;
const SETTLE_MS = 1200;
const AIM_EVERY_MS = 150;
const AIM_FASTER_AFTER_MS = 2000;
const NEXT_BEFORE_SECONDS = 30;
const DOUBLE_TAP_MS = 300;
// Cinema mode's intros go before these kinds only: not trailers, channels or audio.
const INTRO_TYPES: Item['Type'][] = ['Movie', 'Episode', 'Video', 'MusicVideo', 'Recording'];

export default function Player(props: PlayerProps) {
    let video!: HTMLVideoElement;
    // The element as a signal, for the AirPlay route that follows it.
    const [videoEl, setVideoEl] = createSignal<HTMLVideoElement>();
    const airPlay = createAirPlayRoute(videoEl);
    const google = createProtocolRoute(googleCast);
    // The OSD offers the Cast receivers, which are listed once the sender has loaded: load it with the page.
    onMount(() => void preloadCast());
    let subs!: ReturnType<typeof createSubs>;
    const [info, setInfo] = createSignal<Item | Channel | null>(null);
    // The library item, when the page shows one: a live channel has no runtime, chapters or source to read.
    const playable = () => {
        const i = info();
        return i && isItem(i) ? i : null;
    };
    const [showRemaining, setShowRemaining] = createSignal(localPref('enableVideoRemainingTime') === 'true');
    const [error, setError] = createSignal<string | null>(null);
    const [picked, setPicked] = createSignal(false);
    const [time, setTime] = createSignal(0);
    const [length, setLength] = createSignal(0);
    const [paused, setPaused] = createSignal(true);
    const [volume, setVolume] = createSignal(1);
    const [muted, setMuted] = createSignal(false);
    const [speed, setSpeed] = createSignal(1);
    const [fullscreen, setFullscreen] = createSignal(false);
    const [visible, setVisible] = createSignal(true);
    const [loading, setLoading] = createSignal(true);
    let skipBtn: HTMLButtonElement | undefined;
    const [openMenu, setOpenMenu] = createSignal<MenuName | null>(null);
    // Back from these returns to the settings menu that opened them.
    const SUBMENUS: MenuName[] = ['aspect', 'quality', 'repeat'];
    // Speed opens from the OSD too: back returns to settings only when they opened it.
    let speedFromSettings = false;
    const [nextCancelled, setNextCancelled] = createSignal(false);
    const [showStats, setShowStats] = createSignal(false);
    const [showOffset, setShowOffset] = createSignal(false);
    const [subOffset, setSubOffset] = createSignal(0);
    const setOffset = (v: number) => {
        Array.from(video.textTracks).filter((t) => t.mode === 'showing').forEach((t) => shiftCues(t, subOffset(), v));
        setSubOffset(v);
        subs.setOffset(v);
    };
    const [segments, setSegments] = createSignal<Segment[]>([]);
    const [prefs, setPrefs] = createSignal<Record<string, string>>({});
    const ticks = () => time() * TICKS_PER_SECOND;
    const here = () => segments().find((s) => ticks() >= s.StartTicks && ticks() < s.EndTicks - TICKS_PER_SECOND);
    const skipHere = () => {
        const s = here();
        if (s) video.currentTime = s.EndTicks / TICKS_PER_SECOND;
    };
    // « Skip » jumps by itself; « AskToSkip » shows the button below.
    const asked = () => {
        const s = here();
        return s && segmentAction(prefs(), s.Type) === 'AskToSkip' ? s : undefined;
    };
    // A "Play all" queue goes first; otherwise the server's next episode.
    const next = () => queuedAfter(props.item.Id) ?? props.next;

    const total = () => length() || (playable()?.RunTimeTicks ?? 0) / TICKS_PER_SECOND;
    const remaining = () => total() - time();
    const title = () => {
        const item = info();
        if (!item) return props.item.Name;
        return item.Type === 'Episode'
            ? [item.SeriesName, yearLine(item) ?? item.Name].filter(Boolean).join(' - ')
            : item.Name;
    };
    const chapters = createMemo(() =>
        chaptersOf(playable()).map((c, i) => ({ name: c.Name || t('player.chapters.number', { number: i + 1 }), ratio: total() ? c.StartPositionTicks / TICKS_PER_SECOND / total() : 0, ticks: c.StartPositionTicks })),
    );
    // Changes only when playback crosses a chapter: the chapters menu rebuilt on every tick dropped the remote's focus.
    const chapterNow = createMemo(() => chapters().filter((x) => x.ticks <= ticks()).length - 1); // i18n-ignore
    // A clock to the minute: the end time changes only when that text does, not on every tick.
    const endsAtNow = createMemo(() => endsAt(playable()?.RunTimeTicks, time() * TICKS_PER_SECOND));
    const airingId = () => {
        const i = info();
        return i?.Type === 'TvChannel' ? i.CurrentProgram?.Id : undefined;
    };
    const src = () => props.source ?? props.item.Id;
    const media = () => info()?.MediaSources?.find((m) => m.Id?.replace(/-/g, '') === src().replace(/-/g, '')) ?? info()?.MediaSources?.[0];
    const streams = () =>
        (media() as Pick<Item, 'MediaStreams'> | undefined)?.MediaStreams ?? info()?.MediaStreams ?? [];
    const tracks = (type: string) => streams().filter((s) => s.Type === type);
    const subStream = () => (forceBurn() || burned() ? undefined : tracks('Subtitle').find((s) => s.Index === subtitle()));

    const fail = (e: unknown) => setError(e instanceof Error ? e.message : String(e));
    const [forceBurn, setForceBurn] = createSignal(false);
    const { audio, setAudio, subtitle, setSubtitle, key, url, reload, load, destroy, playSession, keyframe, burned } = createStream({
        video: () => video,
        itemId: src(),
        forceBurn,
        runTimeTicks: () => playable()?.RunTimeTicks,
        vp9Source: () => !!playable()?.MediaStreams?.some((m) => m.Codec === 'vp9'),
        fail,
        fallback: () => (startAt = video.currentTime || startAt),
    });

    // Jellyfin's reports, as jellyfin-web's: they log the activity, show the session in `/Sessions` and keep the transcode alive.
    let begun = false;
    const send = (stopped = false): Promise<unknown> => {
        if (props.live) return Promise.resolve(undefined);
        const session = playSession();
        const body = {
            ItemId: props.item.Id,
            MediaSourceId: props.source,
            PositionTicks: Math.floor(video.currentTime * TICKS_PER_SECOND),
            IsPaused: video.paused,
            IsMuted: video.muted,
            VolumeLevel: Math.round(video.volume * 100),
            CanSeek: true,
            AudioStreamIndex: audio() ?? undefined,
            SubtitleStreamIndex: subtitle(),
            PlaySessionId: session,
            PlayMethod: session ? ('Transcode' as const) : ('DirectPlay' as const),
        };
        if (stopped) return Playback_stopped({ body });
        return (begun ? Playback_progress : Playback_start)({ body }).then(() => (begun = true));
    };
    // A refused report is sent again on the next tick, even paused.
    let unsent = false;
    // One stop report per page, as jellyfin-web's: before leaving, playing another item, or unmounting.
    let stopping: Promise<unknown> | undefined;
    const report = () => {
        if (!stopping) void send().then(() => (unsent = false), () => (unsent = true));
    };
    // A playback that never started reports no stop, as jellyfin-web's.
    const sendStop = () => (stopping ??= (begun ? send(true) : Promise.resolve()).catch(() => undefined));

    const stop = () => sendStop().finally(() => router.back());

    const previous = () => queuedBefore(props.item.Id) ?? props.previous;
    const go = (id: string) => {
        const playing = (media() as { DefaultAudioStreamIndex?: number } | undefined)?.DefaultAudioStreamIndex;
        carryTracks(id, streams(), audio() ?? playing ?? null, subtitle());
        void sendStop();
        // As jellyfin-web, one player in the history: back leaves it rather than replaying the item before.
        void router.visit(`/web/items/${id}/play`, { replace: true });
    };
    const playPrevious = () => go(previous()!);
    const playNext = () => {
        if (next()) go(next()!);
    };

    // A new subtitle track starts unshifted.
    createEffect(() => (subStream(), setSubOffset(0)));
    createEffect(() => {
        const s = here();
        if (s && segmentAction(prefs(), s.Type) === 'Skip') skipHere();
    });

    const onEnded = () => {
        if (player.repeat() === 'one' || (player.repeat() === 'all' && !next())) {
            video.currentTime = 0;
            return void video.play().catch(fail);
        }
        void sendStop().finally(() => {
                if (!next()) router.back();
                else if (!nextCancelled()) playNext();
            });
    };

    const togglePlay = () => {
        if (video.paused) void video.play().catch(fail);
        else video.pause();
    };
    // On a TV a seek lands on a key frame: a remote's jumps then show at once, with no seconds of frames decoded first.
    const seek = (sec: number) => {
        video.currentTime = clamp(isTv() ? keyframe(sec, video.currentTime) : sec, 0, total() || Infinity);
    };
    const skip = (sec: number) => seek(video.currentTime + sec);
    const chapterJump = (dir: -1 | 1) => {
        const list = chaptersOf(playable());
        // The video's own position: a seek still under way (paused, a transcode restarting) has not reported its time yet.
        const now = video.currentTime * TICKS_PER_SECOND;
        const target = dir > 0 ? nextChapterStart(list, now) : previousChapterStart(list, now);
        if (target !== null) seek(target / TICKS_PER_SECOND);
        else (dir > 0 ? playNext() : seek(0));
    };
    // Only the direction counts: the lengths are the user's skip preferences, as in jellyfin-web.
    const step = (dir: number) => (dir < 0 ? -(Number(prefs().skipBackLength) || 10000) / 1000 : (Number(prefs().skipForwardLength) || 30000) / 1000);
    const jump = (dir: number) => skip(step(dir));
    // On TV the arrows move a position shown on the bar; it plays from there a moment after the last arrow, or at once on OK; Back drops it.
    const [pending, setPending] = createSignal<number | null>(null);
    const settle = debounce(() => pending() !== null && applyPending(), SETTLE_MS);
    // A held arrow moves the position a few steps a second, faster after a while, as Netflix's scrubbing: at the key repeat rate it would cross a film in seconds.
    let held = { since: 0, last: 0 };
    const aim = (dir: number) => {
        const now = performance.now();
        if (now - held.last < AIM_EVERY_MS) return;
        held.last = now;
        const pace = now - held.since > AIM_FASTER_AFTER_MS ? 4 : 1;
        setPending(clamp((pending() ?? video.currentTime) + pace * step(dir), 0, total() || 0));
        settle();
    };
    const applyPending = () => {
        seek(pending()!);
        setPending(null);
    };
    const setVol = (v: number) => {
        video.volume = clamp(v, 0, 1);
        video.muted = false;
    };
    const toggleMute = () => {
        video.muted = !video.muted;
    };
    // A refused fullscreen leaves playback as it was, as Jellyfin's: it is no playback error.
    const toggleFullscreen = () =>
        (document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen()).catch(() => undefined);
    const togglePip = async () => {
        try {
            if (document.pictureInPictureElement) await document.exitPictureInPicture();
            else await video.requestPictureInPicture();
        } catch (e) {
            fail(e);
        }
    };
    const setRate = (rate: number) => {
        video.playbackRate = rate;
        setOpenMenu(null);
    };

    // A start asked of `player.play` (remote control, SyncPlay) wins over the saved position.
    const startAsked = player.takeStart(props.item.Id);
    let startAt = startAsked ? startAsked / TICKS_PER_SECOND : props.position_seconds;
    const pick = (a: number | null, s: number) => {
        const before = key();
        setAudio(a);
        setSubtitle(s);
        subs.show(subStream(), (media() as { MediaAttachments?: Attachment[] } | undefined)?.MediaAttachments ?? []);
        setOpenMenu(null);
        // Before the first load, the tracks only shape its URL.
        if (!picked()) return;
        // Reported at once, as jellyfin-web does: a stop report does not store tracks.
        report();
        if (key() === before) return;
        startAt = video.currentTime || startAt;
        void reload(startAt);
    };
    const qualities = () => qualityOptions((tracks('Video')[0] as { BitRate?: number } | undefined)?.BitRate ?? 0, maxBitrate());
    // Auto is stored as '', the value Preferences > Lecture shows for it.
    const pickBitrate = (bitrate: number) => {
        const before = key();
        setLocalPref('maxBitrateHome', bitrate ? String(bitrate) : ''), setOpenMenu(null);
        if (key() === before) return;
        startAt = video.currentTime || startAt;
        void reload(startAt);
    };
    const hideLater = debounce(() => (openMenu() || video.paused || pending() !== null ? wake() : setVisible(false)), HIDE_AFTER_MS);
    const wake = () => {
        setVisible(true);
        hideLater();
    };

    // Live TV has no position to move: skips and chapter jumps do nothing there.
    const unlessLive = (f: () => void) => () => props.live || f();
    const actions: KeyActions = {
        Escape: () => (pending() !== null ? setPending(null) : openMenu() ? setOpenMenu(SUBMENUS.includes(openMenu()!) || (openMenu() === 'speed' && speedFromSettings) ? 'settings' : null) : showOffset() ? (setShowOffset(false), focusOpener()) : showStats() ? (setShowStats(false), focusOpener()) : document.fullscreenElement ? void document.exitFullscreen() : void stop()),
        Backspace: () => void stop(),
        ' ': togglePlay,
        k: togglePlay,
        K: togglePlay,
        ArrowLeft: () => jump(-1),
        ArrowRight: () => jump(1),
        ArrowUp: () => setVol(video.volume + 0.1),
        ArrowDown: () => setVol(video.volume - 0.1),
        f: toggleFullscreen,
        F: toggleFullscreen,
        m: toggleMute,
        M: toggleMute,
        j: unlessLive(() => jump(-1)),
        J: unlessLive(() => jump(-1)),
        l: unlessLive(() => jump(1)),
        L: unlessLive(() => jump(1)),
        ...ratioKeys((r) => props.live || seek(total() * r)),
        N: playNext,
        P: () => (previous() ? playPrevious() : seek(0)),
        '>': () => setRate(neighbourSpeed(video.playbackRate, 1)),
        '<': () => setRate(neighbourSpeed(video.playbackRate, -1)),
        PageUp: unlessLive(() => chapterJump(1)),
        PageDown: unlessLive(() => chapterJump(-1)),
        g: () => (setShowOffset(true), setOffset(offsetAt(subOffset() - OFFSET_STEP))),
        G: () => (setShowOffset(true), setOffset(offsetAt(subOffset() - OFFSET_STEP))),
        h: () => (setShowOffset(true), setOffset(offsetAt(subOffset() + OFFSET_STEP))),
        H: () => (setShowOffset(true), setOffset(offsetAt(subOffset() + OFFSET_STEP))),
    };
    // On TV the arrows move the focus through the OSD (nav.ts); on the bar, sideways ones pick a position and OK plays from it or pauses.
    const onBar = () => document.activeElement?.getAttribute('role') === 'slider';
    const tvActions = (): KeyActions => {
        const { ArrowUp, ArrowDown, ArrowLeft, ArrowRight, Escape, ...rest } = actions;
        // Back first hides the OSD over a playing video, as a remote's Back closes what is open before it leaves.
        const back = { Escape: () => (shownBefore && !video.paused && pending() === null && !openMenu() && !showOffset() ? setVisible(false) : Escape()) };
        if (!onBar()) return { ...rest, ...back };
        const seekKeys: KeyActions = props.live ? {} : { ArrowLeft: () => aim(-1), ArrowRight: () => aim(1) };
        return { ...rest, ...back, ...seekKeys, Enter: pending() === null ? togglePlay : applyPending };
    };
    // With the controls shown the arrows move through them, on every device; hidden, a keyboard's up and down set the volume without showing them.
    const onKey = (e: KeyboardEvent) => {
        const shown = isTv() || visible();
        const volume = !shown && (e.key === 'ArrowUp' || e.key === 'ArrowDown');
        keyHandler(() => (shown ? tvActions() : actions), volume ? () => undefined : wake)(e);
    };
    // With the OSD hidden, or the focused control gone (skip intro once pressed), a remote key only shows the OSD, on the bar;
    // a control still on screen (skip intro, up next) keeps every key: OK presses it, the arrows reach its neighbours.
    const WAKE_KEYS = ['ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'Enter'];
    // Whether the OSD showed before this key: every key wakes it before its action runs.
    let shownBefore = false;
    const onHidden = (e: KeyboardEvent) => {
        shownBefore = visible();
        if (!e.repeat) held = { since: performance.now(), last: 0 };
        // A keyboard's keys over hidden controls keep their own actions (volume, skips).
        if (!isTv() && !visible()) return;
        const a = document.activeElement as HTMLElement | null;
        const lost = !a || a === document.body;
        // Down from the bar goes to play/pause below its start, not to whichever button stands nearest its middle.
        if (visible() && e.key === 'ArrowDown' && onBar()) {
            e.preventDefault();
            e.stopImmediatePropagation();
            wake();
            return document.querySelector<HTMLElement>('[data-play]')?.focus();
        }
        // The bar sits between the top row and the buttons: up from the buttons and down from the top both land on it,
        // as jellyfin-web's, not on whatever stands nearest (the clock, a chapter button).
        const toBar = e.key === 'ArrowUp' ? '[data-controls]' : e.key === 'ArrowDown' ? '[data-top]' : null;
        if (visible() && toBar && a?.closest(toBar) && !a.closest('[role=menu]')) {
            e.preventDefault();
            e.stopImmediatePropagation();
            wake();
            return document.querySelector<HTMLElement>('[role=slider]')?.focus();
        }
        if ((visible() && !lost) || !WAKE_KEYS.includes(e.key)) return;
        if (!lost && a.getClientRects().length && getComputedStyle(a).visibility !== 'hidden') return;
        e.preventDefault();
        e.stopImmediatePropagation();
        wake();
        document.querySelector<HTMLElement>('[role=slider]')?.focus();
        // Sideways, the first press already moves the position, as jellyfin-web's seeks with its OSD closed.
        if (!props.live && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) aim(e.key === 'ArrowLeft' ? -1 : 1);
    };

    let lastTap = { at: 0, side: 0 };
    const onSurface = (e: PointerEvent) => {
        if (e.pointerType !== 'touch') return togglePlay();
        const side = e.clientX < window.innerWidth / 2 ? -1 : 1;
        if (Date.now() - lastTap.at < DOUBLE_TAP_MS && side === lastTap.side) {
            jump(side);
            lastTap = { at: 0, side: 0 };
        } else lastTap = { at: Date.now(), side };
    };

    const sync = () => {
        setTime(video.currentTime);
        setLength(video.duration);
        setPaused(video.paused);
        setVolume(video.volume);
        setMuted(video.muted);
        setSpeed(video.playbackRate);
    };
    const events = [
        'timeupdate',
        'durationchange',
        'loadedmetadata',
        'play',
        'pause',
        'volumechange',
        'ratechange',
    ] as const;

    let disposed = false;
    let introsPlayed = false;
    onMount(() => {
        onCleanup(watchMouseIdle());
        subs = createSubs(video, src(), () => (setForceBurn(true), pick(audio(), subtitle())));
        // The item's source carries the tracks the user's language settings pick, as Jellyfin's player starts with.
        const loaded: Promise<Detail | Channel> = props.live ? LiveTv_channel({ path: { channelId: props.item.Id } }) : Items_showForUser({ path: { userId: userId(), itemId: props.item.Id } });
        const carry = takeCarry(props.item.Id);
        const introsDone = takeIntros(props.item.Id);
        const cinema = customPrefs();
        void cinema.then(setPrefs);
        // Asked with the prefs, not after the item: only a video that starts from its beginning and was not reached by go().
        const intros = cinema.then((p) =>
            (p as Record<string, string | null>).enableCinemaMode === 'true' && !props.live && !carry && !introsDone && startAt === 0
                ? Browse_introsForUser({ path: { userId: userId(), itemId: props.item.Id } }).then((r) => r.Items, (): Item[] => [])
                : [],
        );
        void loaded.then(async (item) => {
            if (disposed) return;
            if (!isItem(item) && item.Type !== 'TvChannel') return;
            setInfo(item);
            const list = isItem(item) && INTRO_TYPES.includes(item.Type) ? await intros : [];
            if (disposed) return;
            if (list.length) {
                introsPlayed = true;
                playIntros(list.map((i) => i.Id), props.item.Id);
                return;
            }
            const chosenMedia = (item.MediaSources?.find((m) => m.Id?.replace(/-/g, '') === src().replace(/-/g, '')) ?? item.MediaSources?.[0] ?? {}) as {
                DefaultAudioStreamIndex?: number;
                DefaultSubtitleStreamIndex?: number;
            };
            const chosen = pickedTracks(props.item.Id);
            // Played on from the item before: its tracks, when the user's settings remember them.
            const remember = carry && !chosen ? Users_me().then((u) => u.Configuration, () => undefined) : null;
            return Promise.resolve(remember).then((cfg) => {
                const next = (chosenMedia as Pick<Item, 'MediaStreams'>).MediaStreams ?? item.MediaStreams ?? [];
                const match = (on: boolean | undefined, at: number | null, type: 'Audio' | 'Subtitle') =>
                    on !== false && carry ? rankStream(carry.streams, at, next, type) : null;
                const audio = match(cfg?.RememberAudioSelections, carry?.audio ?? null, 'Audio');
                const sub = match(cfg?.RememberSubtitleSelections, carry?.subtitle ?? null, 'Subtitle');
                pick(
                    chosen?.audioStreamIndex ?? audio ?? chosenMedia.DefaultAudioStreamIndex ?? null,
                    chosen?.subtitleStreamIndex ?? sub ?? chosenMedia.DefaultSubtitleStreamIndex ?? -1,
                );
            });
        }, fail).then(() => disposed || introsPlayed || setPicked(true));
        if (!props.live) void loadSegments(props.item.Id).then(setSegments);
        // The first load waits for the bandwidth and the picked tracks: its URL carries both. HLS starts at the resume point.
        measure();
        // On TV the OSD fading out hands OK to the skip button, the one control still on screen.
        if (isTv()) createEffect(on(visible, (v) => !v && skipBtn?.isConnected && skipBtn.focus(), { defer: true }));
        createEffect(on(() => bandwidth() !== undefined && picked(), (ready) => ready && (props.live ? load(props.stream) : void reload(startAt))));
        applyAspect(video, localPref('aspectRatio', 'auto'));
        subs.setAspect(localPref('aspectRatio', 'auto'));
        // `autoplay` alone waits for a gesture in some WebViews; a refused play leaves the OSD's play button.
        makeTimer(() => {
            if (!video.paused || unsent) report();
        }, 10000, setInterval);

        // Until the first `playing` of a load, `canplay` retries a refused or interrupted play(), as jellyfin-web does.
        let started = false;
        makeEventListener(video, 'loadstart', () => (started = false));
        // hls.js recovering from a media error attaches a new source: it resumes where playback was, not at the page's start.
        makeEventListener(video, 'timeupdate', () => video.currentTime && (startAt = video.currentTime));
        makeEventListener(video, 'loadedmetadata', () => {
            // A live stream starts at its live edge: it has no resume point.
            if (!props.live) video.currentTime = startAt;
            video.play().catch(() => undefined);
        });
        makeEventListener(video, 'canplay', () => {
            setLoading(false);
            if (!started && video.paused) video.play().catch(() => undefined);
        });
        makeEventListener(video, 'playing', () => ((started = true), setLoading(false)));
        makeEventListener(video, 'waiting', () => setLoading(true));
        makeEventListener(video, 'seeking', () => setLoading(true));
        // A seek within what is buffered fires no canplay again.
        makeEventListener(video, 'seeked', () => setLoading(video.readyState < 3));
        makeEventListener(video, 'loadstart', () => setLoading(true));
        // An ended video pauses too: its stop report follows from `ended`.
        makeEventListener(video, 'pause', () => video.ended || report());
        makeEventListener(video, 'ended', onEnded);
        events.forEach((ev) => makeEventListener(video, ev, sync));
        // webOS's MSE fires timeupdate once and then never while playing: the clock reads the position itself.
        makeTimer(() => !video.paused && setTime(video.currentTime), 250, setInterval);
        makeEventListener(window, 'keydown', onKey);
        makeEventListener(window, 'keydown', onHidden, { capture: true });
        // Wheel up raises the volume; ignored while a menu is open, where it may scroll.
        makeEventListener(window, 'wheel', (e: WheelEvent) => {
            if (openMenu() || !e.deltaY) return;
            setVol(video.volume - Math.sign(e.deltaY) * 0.1);
            wake();
        });
        makeEventListener(document, 'fullscreenchange', () => setFullscreen(Boolean(document.fullscreenElement)));
        // The Android app's media session and back button, only inside the app.
        let unbind = () => undefined as void;
        if (window.NativeShell) void import('../platform/native').then((m) => disposed || (unbind = m.bindPlayer(video, props.item, () => void stop())));
        const detach = player.attachVideo(video, props.item.Id, playSession);
        connectRemote();
        wake();

        onCleanup(() => {
            disposed = true;
            // left for its intros: it never started, so there is no stop to report
            if (!introsPlayed) void sendStop();
            unbind();
            detach();
            hideLater.clear();
            destroy();
            subs.dispose();
        });
    });

    // A <track> still loading holds the video (HTML's pending text tracks), and the first extraction reads the whole
    // file: fetched apart, as jellyfin-web does, it plays on and the subtitles show once there.
    const [vtt] = createResource(
        () => tracks('Subtitle').find((s) => s.Index === subtitle() && kindOf(s) === 'text'),
        async (s) => {
            const url = `/videos/${src()}/${src()}/subtitles/${s.Index}/stream.vtt`;
            // A failed fetch shows no subtitles: a rejected resource would throw in the effects reading it.
            const blob = await fetch(`${url}?ApiKey=${encodeURIComponent(authToken())}`)
                .then((res) => (res.ok ? res.blob() : null))
                .catch(() => null);
            return [s, blob ? URL.createObjectURL(blob) : '', url] as const;
        },
    );
    // A resource keeps its last value when the source empties: only the track still chosen shows.
    const shown = () => {
        const v = vtt.state === 'ready' ? vtt() : undefined;
        return v?.[1] && v[2] === `/videos/${src()}/${src()}/subtitles/${subtitle()}/stream.vtt` ? v : undefined;
    };
    createEffect(on(vtt, (now, before) => before && before !== now && URL.revokeObjectURL(before[1])));
    onCleanup(() => vtt.latest?.[1] && URL.revokeObjectURL(vtt.latest[1]));

    return (
        <div
            class={`anim-pop relative h-screen w-screen overflow-hidden bg-black ${visible() ? '' : 'cursor-none'}`}
            onPointerMove={wake}
            onPointerDown={wake}
        >
            <Slot name="player.overlay" ctx={{ item: props.item, video: () => video }} />
            <video
                ref={(el) => {
                    video = el;
                    setVideoEl(el);
                }}
                autoplay
                class="absolute inset-0 h-full w-full"
            >
                <Show when={shown()} keyed>
                    {([s, url]) => (
                        <track
                            kind="subtitles"
                            srclang={s.Language ?? undefined}
                            label={label(s)}
                            src={url}
                            ref={(el) => queueMicrotask(() => (el.track.mode = 'showing'))}
                            onLoad={(e) => shiftCues(e.currentTarget.track, 0, subOffset())}
                        />
                    )}
                </Show>
            </video>
            <div class="absolute inset-0" onPointerUp={onSurface} />
            <Show when={loading() && !error()}>
                <div class="spinner pointer-events-none absolute left-1/2 top-1/2 -ml-8 -mt-8 h-16 w-16 rounded-full border-4 border-white/30 border-t-white" role="status" aria-label={t('common.loading')} />
            </Show>
            <Osd
                video={() => video}
                title={title()}
                endsAt={endsAtNow()}
                visible={visible()}
                paused={paused()}
                time={time()}
                total={total()}
                volume={volume()}
                muted={muted()}
                speed={speed()}
                fullscreen={fullscreen()}
                pip={document.pictureInPictureEnabled}
                routes={[google, airPlay]}
                next={Boolean(next())}
                previous={Boolean(previous())}
                live={props.live}
                chapters={chapters()}
                itemId={props.item.Id}
                trick={pickTrick(info() as TrickSource | null, media()?.Id ?? src())}
                record={airingId() ? <RecordButton programId={airingId()!} /> : undefined}
                remaining={showRemaining()}
                onToggleRemaining={() => {
                    setShowRemaining(!showRemaining());
                    setLocalPref('enableVideoRemainingTime', String(showRemaining()));
                }}
                popup={
                    <>
                        <Popup
                            menu={openMenu()}
                            speed={speed()}
                            audio={audio()}
                            subtitle={subtitle()}
                            tracks={tracks}
                            onRate={setRate}
                            onAudio={(a) => pick(a, subtitle())}
                            onSubtitle={(s) => pick(audio(), s)}
                        />
                        {openMenu() === 'chapters' && (
                            <Menu
                                title={t('player.controls.chapters')}
                                items={chapters().map((c, i) => ({
                                    label: c.name,
                                    active: i === chapterNow(),
                                    onPick: () => (seek(c.ticks / TICKS_PER_SECOND), setOpenMenu(null)),
                                }))}
                            />
                        )}
                        {openMenu() === 'settings' && (
                            <Menu title={t('player.settings.title')} items={[
                                { label: t('player.settings.aspectCurrent', { value: t(ASPECTS.find((a) => a.id === localPref('aspectRatio', 'auto'))?.key ?? 'player.settings.auto') }), onPick: () => setOpenMenu('aspect') },
                                { label: t('player.settings.speedCurrent', { value: `${speed()}x` }), onPick: () => ((speedFromSettings = true), setOpenMenu('speed')) },
                                { label: t('player.settings.qualityCurrent', { value: qualities().find((q) => q.active)?.label ?? t('player.settings.auto') }), onPick: () => setOpenMenu('quality') },
                                ...(total() ? [{ label: t('player.settings.repeatCurrent', { value: t(REPEATS.find((r) => r.id === player.repeat())!.key) }), onPick: () => setOpenMenu('repeat') }] : []),
                                { label: t('player.settings.stats'), active: showStats(), preload: () => Stats.preload(), onPick: () => (setShowStats(!showStats()), setOpenMenu(null)) },
                                ...(subtitle() === -1 ? [] : [{ label: t('player.sync.title'), active: showOffset(), preload: () => SubtitleSync.preload(), onPick: () => (setShowOffset(!showOffset()), setOpenMenu(null)) }]),
                            ]} />
                        )}
                        {openMenu() === 'quality' && (
                            <Menu title={t('player.settings.quality')} items={qualities().map((q) => ({ label: q.label, active: q.active, onPick: () => pickBitrate(q.bitrate) }))} />
                        )}
                        {openMenu() === 'repeat' && (
                            <Menu title={t('player.settings.repeatMode')} items={REPEATS.map((r) => ({ label: t(r.key),active: r.id === player.repeat(), onPick: () => (player.setRepeat(r.id), setOpenMenu(null)) }))} />
                        )}
                        {openMenu() === 'aspect' && (
                            <Menu title={t('player.settings.aspect')} items={ASPECTS.map((a) => ({ label: t(a.key),active: a.id === localPref('aspectRatio', 'auto'), onPick: () => (applyAspect(video, a.id), subs.setAspect(a.id), setLocalPref('aspectRatio', a.id), setOpenMenu(null)) }))} />
                        )}
                    </>
                }
                onBack={() => void stop()}
                onTogglePlay={togglePlay}
                onSkip={jump}
                onSeek={seek}
                preview={pending()}
                onVolume={setVol}
                onMute={toggleMute}
                onNext={playNext}
                onPrevious={playPrevious}
                onPlay={go}
                onChapter={chapterJump}
                onMenu={(m) => ((speedFromSettings = false), setOpenMenu(openMenu() === m ? null : m))}
                onCloseMenus={() => setOpenMenu(null)}
                onFullscreen={() => void toggleFullscreen()}
                onPip={() => void togglePip()}
            />
            <style>{cueCss(prefs())}</style>
            <Show when={!openMenu() && asked()}>
                {(seg) => (
                    <button
                        ref={(el) => {
                            skipBtn = el;
                            if (isTv() && !visible()) queueMicrotask(() => el.focus());
                        }}
                        type="button"
                        data-nav
                        class="bare focusable absolute right-4 bottom-36 h-12 rounded bg-panel/95 px-4 font-medium"
                        onClick={skipHere}
                    >
                        {seg().Type === 'Intro' ? t('player.controls.skipIntro') : seg().Type === 'Outro' ? t('player.controls.skipOutro') : t('player.controls.skip')}
                    </button>
                )}
            </Show>
            {Boolean(next()) && !nextCancelled() && total() > 0 && remaining() <= NEXT_BEFORE_SECONDS && (
                <div class="popover absolute right-4 bottom-36 flex items-center space-x-3">
                    <span>{t('player.controls.nextEpisodeIn', { seconds: Math.min(10, Math.ceil(remaining())) })}</span>
                    <button
                        // As skip intro: the remote lands on it, so OK plays on and the arrows reach Cancel.
                        ref={(el) => isTv() && !visible() && queueMicrotask(() => el.focus())}
                        type="button"
                        data-nav
                        class="primary"
                        onClick={playNext}
                    >
                        {t('common.play')}
                    </button>
                    <button
                        type="button"
                        data-nav
                        class="bare focusable h-12 rounded px-4"
                        onClick={() => setNextCancelled(true)}
                    >
                        {t('common.cancel')}
                    </button>
                </div>
            )}
            {showStats() && <Stats video={video} item={info()} url={url()} onClose={() => (setShowStats(false), focusOpener())} />}
            {showOffset() && <SubtitleSync value={subOffset()} onChange={setOffset} onClose={() => (setShowOffset(false), focusOpener())} />}
            <Show when={error()}>
                {(msg) => (
                    <div class="absolute inset-0 grid place-items-center bg-black/70">
                        <div role="alert" class="surface anim-pop w-112 max-w-[90vw] space-y-4 p-6 text-center">
                            <h2 class="text-xl font-medium">{t('player.error.title')}</h2>
                            <p>{t('player.error.body')}</p>
                            <p class="text-xs text-muted">{msg()}</p>
                            <div class="flex justify-center space-x-3">
                                <button
                                    type="button"
                                    data-nav
                                    ref={(el) => queueMicrotask(() => el.focus())}
                                    class="primary"
                                    onClick={() => {
                                        setError(null);
                                        void reload(startAt);
                                    }}
                                >
                                    {t('player.error.retry')}
                                </button>
                                <button
                                    type="button"
                                    data-nav
                                    class="bare focusable h-12 rounded px-4"
                                    onClick={() => router.back()}
                                >
                                    {t('common.back')}
                                </button>
                            </div>
                        </div>
                    </div>
                )}
            </Show>
        </div>
    );
}
