import { router } from 'inertia-adapter-solid';
import { Show, createEffect, createSignal, onCleanup, onMount } from 'solid-js';
import { api, endsAt, userId, yearLine } from '../api';
import Menu from '../components/Player/Menu';
import { player } from '../components/Player/controller';
import { cueCss, customPrefs, loadSegments, maxBitrate, maxWidth, segmentAction } from '../components/Player/prefs';
import type { Segment } from '../components/Player/prefs';
import { connectRemote } from '../components/Player/remote';
import Osd, { clamp } from '../components/Player/Osd';
import type { MenuName } from '../components/Player/Osd';
import { bindPlayer, pickedTracks, queuedAfter } from '../native';
import type { BaseItem } from '../types';

type PlayerProps = {
    item: { Id: string; Name: string };
    stream: string;
    position_seconds: number;
    next: string | null;
};

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];
const TICKS_PER_SECOND = 10_000_000;
const HIDE_AFTER_MS = 3000;
const NEXT_BEFORE_SECONDS = 30;
const DOUBLE_TAP_MS = 300;

export default function Player(props: PlayerProps) {
    let video!: HTMLVideoElement;
    const [info, setInfo] = createSignal<BaseItem | null>(null);
    const [error, setError] = createSignal<string | null>(null);
    const [time, setTime] = createSignal(0);
    const [length, setLength] = createSignal(0);
    const [paused, setPaused] = createSignal(true);
    const [volume, setVolume] = createSignal(1);
    const [muted, setMuted] = createSignal(false);
    const [speed, setSpeed] = createSignal(1);
    const [fullscreen, setFullscreen] = createSignal(false);
    const [visible, setVisible] = createSignal(true);
    const [openMenu, setOpenMenu] = createSignal<MenuName | null>(null);
    const [nextCancelled, setNextCancelled] = createSignal(false);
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

    const total = () => length() || (info()?.RunTimeTicks ?? 0) / TICKS_PER_SECOND;
    const remaining = () => total() - time();
    const upNext = () => Boolean(next()) && !nextCancelled() && total() > 0 && remaining() <= NEXT_BEFORE_SECONDS;
    const title = () => {
        const item = info();
        if (!item) return props.item.Name;
        return item.Type === 'Episode'
            ? [item.SeriesName, yearLine(item) ?? item.Name].filter(Boolean).join(' - ')
            : item.Name;
    };
    const tracks = (type: string) => (info()?.MediaStreams ?? []).filter((s) => s.Type === type);
    const [audio, setAudio] = createSignal<number | null>(null);
    const [subtitle, setSubtitle] = createSignal(-1);
    const chosenSubtitle = () => tracks('Subtitle').find((s) => s.Index === subtitle());
    const textSubtitle = () => (chosenSubtitle()?.IsTextSubtitleStream ? chosenSubtitle() : undefined);
    // The direct stream plays the file's default audio and no subtitle: another audio track or a drawn (image) subtitle needs HLS.
    const source = () => {
        const audios = tracks('Audio');
        const fileAudio = (audios.find((s) => s.IsDefault) ?? audios[0])?.Index;
        const burn = chosenSubtitle() && !textSubtitle();
        // A bitrate or size cap below the file's own needs the transcode.
        const video = tracks('Video')[0] as { BitRate?: number; Width?: number } | undefined;
        const capped = (maxBitrate() > 0 && (video?.BitRate ?? 0) > maxBitrate()) || (maxWidth() > 0 && (video?.Width ?? 0) > maxWidth());
        if (!burn && !capped && (audio() === null || audio() === fileAudio)) return props.stream;
        const query = new URLSearchParams();
        if (capped && maxBitrate()) query.set('VideoBitRate', String(maxBitrate()));
        if (capped && maxWidth()) query.set('MaxWidth', String(maxWidth()));
        if (audio() !== null) query.set('AudioStreamIndex', String(audio()));
        if (burn) query.set('SubtitleStreamIndex', String(subtitle()));
        return `/web/items/${props.item.Id}/hls/main.m3u8?${query}`;
    };

    const fail = (e: unknown) => setError(e instanceof Error ? e.message : String(e));

    const send = (stopped = false) => {
        const body = { position_seconds: Math.floor(video.currentTime) };
        const token = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/)?.[1] ?? '';
        return fetch(`/web/items/${props.item.Id}/progress`, {
            method: 'POST',
            headers: {
                'content-type': 'application/json',
                accept: 'application/json',
                'x-xsrf-token': decodeURIComponent(token),
            },
            body: JSON.stringify(stopped ? { ...body, stopped: true } : body),
        });
    };

    const stop = () =>
        send(true)
            .catch(() => undefined)
            .finally(() => history.back());

    const playNext = () => {
        if (next()) void router.visit(`/web/items/${next()}/play`);
    };

    createEffect(() => {
        const s = here();
        if (s && segmentAction(prefs(), s.Type) === 'Skip') skipHere();
    });

    const onEnded = () =>
        send(true)
            .catch(() => undefined)
            .finally(() => {
                if (!next()) history.back();
                else if (!nextCancelled()) playNext();
            });

    const togglePlay = () => {
        if (video.paused) void video.play().catch(fail);
        else video.pause();
    };
    const seek = (sec: number) => {
        video.currentTime = clamp(sec, 0, total() || Infinity);
    };
    const skip = (sec: number) => seek(video.currentTime + sec);
    // Only the direction counts: the lengths are the user's skip preferences, as in jellyfin-web.
    const jump = (dir: number) =>
        skip(dir < 0 ? -(Number(prefs().skipBackLength) || 10000) / 1000 : (Number(prefs().skipForwardLength) || 30000) / 1000);
    const setVol = (v: number) => {
        video.volume = clamp(v, 0, 1);
        video.muted = false;
    };
    const toggleMute = () => {
        video.muted = !video.muted;
    };
    const toggleFullscreen = async () => {
        try {
            if (document.fullscreenElement) await document.exitFullscreen();
            else await document.documentElement.requestFullscreen();
        } catch (e) {
            fail(e);
        }
    };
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

    let hls: { destroy(): void } | undefined;
    // A start asked of `player.play` (remote control, SyncPlay) wins over the saved position.
    const startAsked = player.takeStart(props.item.Id);
    let startAt = startAsked ? startAsked / TICKS_PER_SECOND : props.position_seconds;
    const load = (url: string) => {
        hls?.destroy();
        hls = undefined;
        if (!url.includes('.m3u8')) {
            video.src = url;
            return;
        }
        // As Jellyfin, hls.js wherever MSE exists: the native HLS of Android WebViews seeks and switches badly.
        void import('hls.js').then(({ default: Hls }) => {
            if (!Hls.isSupported()) {
                video.src = url;
                return;
            }
            const player = new Hls();
            player.on(Hls.Events.ERROR, (_, data) => data.fatal && fail(data.details));
            player.loadSource(url);
            player.attachMedia(video);
            hls = player;
        }, fail);
    };
    const pick = (a: number | null, s: number) => {
        const before = source();
        setAudio(a);
        setSubtitle(s);
        setOpenMenu(null);
        if (source() === before) return;
        startAt = video.currentTime || startAt;
        load(source());
    };
    const label = (s: { DisplayTitle?: string; Index: number }) => s.DisplayTitle ?? `Piste ${s.Index}`;

    const popup = () => {
        switch (openMenu()) {
            case 'speed':
                return (
                    <Menu
                        title="Vitesse"
                        items={SPEEDS.map((s) => ({ label: `${s}x`, active: s === speed(), onPick: () => setRate(s) }))}
                    />
                );
            case 'audio':
                return (
                    <Menu
                        title="Pistes audio"
                        items={tracks('Audio').map((s) => ({
                            label: label(s),
                            active: s.Index === audio(),
                            onPick: () => pick(s.Index, subtitle()),
                        }))}
                    />
                );
            case 'subtitle':
                return (
                    <Menu
                        title="Sous-titres"
                        items={[
                            { label: 'Aucun', active: subtitle() === -1, onPick: () => pick(audio(), -1) },
                            ...tracks('Subtitle').map((s) => ({
                                label: label(s),
                                active: s.Index === subtitle(),
                                onPick: () => pick(audio(), s.Index),
                            })),
                        ]}
                    />
                );
            default:
                return null;
        }
    };

    let hideTimer = 0;
    const hide = () => (openMenu() || video.paused ? wake() : setVisible(false));
    const wake = () => {
        setVisible(true);
        clearTimeout(hideTimer);
        hideTimer = window.setTimeout(hide, HIDE_AFTER_MS);
    };

    const keys: Record<string, () => void> = {
        Escape: () => (openMenu() ? setOpenMenu(null) : document.fullscreenElement ? void document.exitFullscreen() : void stop()),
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
    };
    const onKey = (e: KeyboardEvent) => {
        wake();
        const action = keys[e.key];
        // Inputs keep their own keys (volume slider); Space on a focused button clicks it.
        if (!action || e.target instanceof HTMLInputElement || (e.key === ' ' && e.target instanceof HTMLButtonElement))
            return;
        e.preventDefault();
        action();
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
    const onFullscreenChange = () => setFullscreen(Boolean(document.fullscreenElement));

    onMount(() => {
        // The item's source carries the tracks the user's language settings pick, as Jellyfin's player starts with.
        void api<BaseItem>(`/Users/${userId()}/Items/${props.item.Id}`).then((item) => {
            setInfo(item);
            const media = (item.MediaSources?.[0] ?? {}) as {
                DefaultAudioStreamIndex?: number;
                DefaultSubtitleStreamIndex?: number;
            };
            const chosen = pickedTracks(props.item.Id);
            pick(
                chosen?.audioStreamIndex ?? media.DefaultAudioStreamIndex ?? null,
                chosen?.subtitleStreamIndex ?? media.DefaultSubtitleStreamIndex ?? -1,
            );
        }, fail);
        void customPrefs().then(setPrefs);
        void loadSegments(props.item.Id).then(setSegments);
        load(props.stream);
        // `autoplay` alone waits for a gesture in some WebViews; a refused play leaves the OSD's play button.
        const onMeta = () => {
            video.currentTime = startAt;
            video.play().catch(() => undefined);
        };
        const onPause = () => void send();
        const timer = setInterval(() => {
            if (!video.paused) void send();
        }, 10000);

        video.addEventListener('loadedmetadata', onMeta);
        video.addEventListener('pause', onPause);
        video.addEventListener('ended', onEnded);
        events.forEach((ev) => video.addEventListener(ev, sync));
        window.addEventListener('keydown', onKey);
        document.addEventListener('fullscreenchange', onFullscreenChange);
        const unbind = bindPlayer(video, props.item);
        const detach = player.attachVideo(video, props.item.Id);
        connectRemote();
        wake();

        onCleanup(() => {
            unbind();
            detach();
            clearInterval(timer);
            clearTimeout(hideTimer);
            hls?.destroy();
            video.removeEventListener('loadedmetadata', onMeta);
            video.removeEventListener('pause', onPause);
            video.removeEventListener('ended', onEnded);
            events.forEach((ev) => video.removeEventListener(ev, sync));
            window.removeEventListener('keydown', onKey);
            document.removeEventListener('fullscreenchange', onFullscreenChange);
        });
    });

    return (
        <div
            class={`anim-pop relative h-screen w-screen overflow-hidden bg-black ${visible() ? '' : 'cursor-none'}`}
            onPointerMove={wake}
            onPointerDown={wake}
        >
            <video ref={(el) => (video = el)} autoplay class="absolute inset-0 h-full w-full">
                <Show when={textSubtitle()} keyed>
                    {(s) => (
                        <track
                            kind="subtitles"
                            srclang={s.Language}
                            label={label(s)}
                            src={`/videos/${props.item.Id}/${props.item.Id}/subtitles/${s.Index}/stream.vtt`}
                            ref={(el) => queueMicrotask(() => (el.track.mode = 'showing'))}
                        />
                    )}
                </Show>
            </video>
            <div class="absolute inset-0" onPointerUp={onSurface} />
            <Osd
                title={title()}
                endsAt={endsAt(info()?.RunTimeTicks, time() * TICKS_PER_SECOND)}
                visible={visible()}
                paused={paused()}
                time={time()}
                total={total()}
                volume={volume()}
                muted={muted()}
                speed={speed()}
                fullscreen={fullscreen()}
                pip={document.pictureInPictureEnabled}
                next={Boolean(next())}
                popup={popup()}
                onBack={() => void stop()}
                onTogglePlay={togglePlay}
                onSkip={jump}
                onSeek={seek}
                onVolume={setVol}
                onMute={toggleMute}
                onNext={playNext}
                onMenu={(m) => setOpenMenu(openMenu() === m ? null : m)}
                onFullscreen={() => void toggleFullscreen()}
                onPip={() => void togglePip()}
            />
            <style>{cueCss(prefs())}</style>
            <Show when={asked()}>
                {(seg) => (
                    <button type="button" data-nav class="focusable absolute right-4 bottom-36 h-12 rounded bg-panel/95 px-4 font-medium" onClick={skipHere}>
                        {seg().Type === 'Intro' ? "Passer l'intro" : seg().Type === 'Outro' ? 'Passer le générique' : 'Passer'}
                    </button>
                )}
            </Show>
            <Show when={upNext()}>
                <div class="absolute right-4 bottom-36 flex items-center space-x-3 rounded-lg bg-panel/95 p-3 text-sm">
                    <span>Épisode suivant dans {Math.min(10, Math.ceil(remaining()))} s</span>
                    <button
                        type="button"
                        data-nav
                        class="focusable h-12 rounded bg-accent px-4 font-medium text-white"
                        onClick={playNext}
                    >
                        Lire
                    </button>
                    <button
                        type="button"
                        data-nav
                        class="focusable h-12 rounded px-4"
                        onClick={() => setNextCancelled(true)}
                    >
                        Annuler
                    </button>
                </div>
            </Show>
            <Show when={error()}>
                {(msg) => (
                    <div class="absolute inset-0 grid place-items-center bg-black/70">
                        <div role="alert" class="anim-pop w-[28rem] max-w-[90vw] space-y-4 rounded-lg bg-panel p-6 text-center">
                            <h2 class="text-xl font-medium">Erreur de lecture</h2>
                            <p>Ce média ne peut pas être lu.</p>
                            <p class="text-xs text-muted">{msg()}</p>
                            <div class="flex justify-center space-x-3">
                                <button
                                    type="button"
                                    data-nav
                                    ref={(el) => queueMicrotask(() => el.focus())}
                                    class="focusable h-12 rounded bg-accent px-4 font-medium text-white"
                                    onClick={() => {
                                        setError(null);
                                        load(source());
                                    }}
                                >
                                    Réessayer
                                </button>
                                <button
                                    type="button"
                                    data-nav
                                    class="focusable h-12 rounded px-4"
                                    onClick={() => history.back()}
                                >
                                    Retour
                                </button>
                            </div>
                        </div>
                    </div>
                )}
            </Show>
        </div>
    );
}
