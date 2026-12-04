import { For, Show, createResource, onCleanup, onMount } from 'solid-js';
import { api } from '../../../api';
import { Notice, message } from './shared';

export type Session = {
    Id: string;
    UserName: string;
    Client: string;
    DeviceName: string;
    ApplicationVersion?: string;
    NowPlayingItem?: { Name: string; RunTimeTicks?: number };
    PlayState?: { IsPaused?: boolean; PositionTicks?: number };
};

const progress = (s: Session) => {
    const total = s.NowPlayingItem?.RunTimeTicks;
    return total ? Math.min(100, ((s.PlayState?.PositionTicks ?? 0) / total) * 100) : 0;
};

/** Active devices, refreshed every 10 s while the tab is visible. */
export default function Sessions() {
    const [sessions, { refetch }] = createResource(() => api<Session[]>('/Sessions'));
    let timer: number | undefined;
    const start = () => {
        timer ??= window.setInterval(() => void refetch(), 10_000);
    };
    const stop = () => {
        clearInterval(timer);
        timer = undefined;
    };
    const visibility = () => {
        if (document.hidden) stop();
        else {
            void refetch();
            start();
        }
    };
    onMount(() => {
        document.addEventListener('visibilitychange', visibility);
        if (!document.hidden) start();
    });
    onCleanup(() => {
        stop();
        document.removeEventListener('visibilitychange', visibility);
    });

    return (
        <section class="rounded-lg bg-raised p-4 lg:col-span-2">
            <h2 class="mb-4 text-lg font-semibold">Appareils actifs</h2>
            <Notice text={sessions.error && message(sessions.error)} />
            <ul class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                <For each={sessions()} fallback={<li class="text-muted">Aucun appareil actif</li>}>
                    {(s) => (
                        <li class="flex flex-col space-y-2 rounded-lg bg-panel p-4">
                            <p class="font-medium">{s.UserName}</p>
                            <p class="text-sm text-muted">
                                {s.Client} {s.ApplicationVersion}
                            </p>
                            <p class="text-sm">{s.DeviceName}</p>
                            <Show when={s.NowPlayingItem}>
                                {(item) => (
                                    <>
                                        <p class="truncate text-sm">
                                            {item().Name}
                                            <Show when={s.PlayState?.IsPaused}> (en pause)</Show>
                                        </p>
                                        <div class="h-1 rounded bg-white/10">
                                            <div class="h-1 rounded bg-accent" style={{ width: `${progress(s)}%` }} />
                                        </div>
                                    </>
                                )}
                            </Show>
                        </li>
                    )}
                </For>
            </ul>
        </section>
    );
}
