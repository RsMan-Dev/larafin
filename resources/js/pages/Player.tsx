import { router } from 'inertia-adapter-solid';
import { onCleanup, onMount } from 'solid-js';
import { bindPlayer } from '../native';

type PlayerProps = { item: { id: string; name: string }; stream: string; position_seconds: number; next: string | null };

export default function Player(props: PlayerProps) {
    let video!: HTMLVideoElement;

    const send = (stopped = false) => {
        const body = { position_seconds: Math.floor(video.currentTime) };
        const token = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/)?.[1] ?? '';
        return fetch(`/web/items/${props.item.id}/progress`, {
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

    const onEnded = () =>
        send(true)
            .catch(() => undefined)
            .finally(() => (props.next ? router.visit(`/web/items/${props.next}/play`) : history.back()));

    const onKey = (e: KeyboardEvent) => {
        switch (e.key) {
            case 'Escape':
            case 'Backspace':
                e.preventDefault();
                void stop();
                break;
            case 'Enter':
            case ' ':
                e.preventDefault();
                if (video.paused) void video.play();
                else video.pause();
                break;
            case 'ArrowLeft':
                e.preventDefault();
                video.currentTime -= 10;
                break;
            case 'ArrowRight':
                e.preventDefault();
                video.currentTime += 10;
                break;
        }
    };

    onMount(() => {
        let hls: { destroy(): void } | undefined;
        if (!props.stream.endsWith('.m3u8') || video.canPlayType('application/vnd.apple.mpegurl'))
            video.src = props.stream;
        else
            void import('hls.js').then(({ default: Hls }) => {
                const player = new Hls();
                player.loadSource(props.stream);
                player.attachMedia(video);
                hls = player;
            });
        const onMeta = () => {
            video.currentTime = props.position_seconds;
        };
        const onPause = () => void send();
        const timer = setInterval(() => {
            if (!video.paused) void send();
        }, 10000);

        video.addEventListener('loadedmetadata', onMeta);
        video.addEventListener('pause', onPause);
        video.addEventListener('ended', onEnded);
        window.addEventListener('keydown', onKey);
        const unbind = bindPlayer(video, props.item);

        onCleanup(() => {
            unbind();
            clearInterval(timer);
            hls?.destroy();
            video.removeEventListener('loadedmetadata', onMeta);
            video.removeEventListener('pause', onPause);
            video.removeEventListener('ended', onEnded);
            window.removeEventListener('keydown', onKey);
        });
    });

    return <video ref={(el) => (video = el)} autoplay controls class="h-screen w-screen bg-black" />;
}
