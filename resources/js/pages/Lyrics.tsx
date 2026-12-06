import { Show, createEffect, onCleanup, onMount } from 'solid-js';
import { router } from 'inertia-adapter-solid';
import AppShell from '../components/templates/AppShell';
import LyricsView from '../components/organisms/Player/LyricsView';
import { nowPlaying } from '../components/organisms/Player/nowplaying';
import { installNav } from '../nav';

export default function Lyrics() {
    onMount(() => onCleanup(installNav()));
    const item = () => nowPlaying().item;

    // Nothing to read once the audio stops or when the current item is a video.
    createEffect(() => {
        const it = item();
        if (!it || it.MediaType !== 'Audio') void router.visit('/web');
    });

    return (
        <AppShell title="Paroles" back>
            <Show when={item()}>
                {(it) => (
                    <>
                        <h1 class="mb-1 text-2xl font-semibold">{it().Name}</h1>
                        <p class="mb-6 text-muted">{(it().Artists as string[] | undefined)?.join(', ')}</p>
                        <LyricsView itemId={it().Id} />
                    </>
                )}
            </Show>
        </AppShell>
    );
}
