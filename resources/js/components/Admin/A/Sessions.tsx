import { For, Show, createResource, createSignal, onCleanup, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import { api } from '../../../api';
import Icon from '../../Icon';
import Dialog from '../../Dialog';
import { Notice, message } from './shared';

export type Session = {
    Id: string;
    UserName: string;
    Client: string;
    DeviceName: string;
    ApplicationVersion?: string;
    SupportsRemoteControl?: boolean;
    NowPlayingItem?: { Name: string; RunTimeTicks?: number };
    PlayState?: { IsPaused?: boolean; PositionTicks?: number };
};

const progress = (s: Session) => {
    const total = s.NowPlayingItem?.RunTimeTicks;
    return total ? Math.min(100, ((s.PlayState?.PositionTicks ?? 0) / total) * 100) : 0;
};

const flat = 'focusable grid h-9 w-9 place-items-center rounded-full text-soft hover:bg-white/10';

/** Active devices, refreshed every 10 s while the tab is visible. */
export default function Sessions() {
    const [sessions, { refetch }] = createResource(() => api<Session[]>('/Sessions'));
    const [target, setTarget] = createSignal<Session>();
    const [text, setText] = createSignal('');
    const [error, setError] = createSignal('');
    const send = (call: Promise<unknown>) => call.then(() => setError(''), (e) => setError(message(e)));
    const playing = (s: Session, command: string) => send(api(`/Sessions/${s.Id}/Playing/${command}`, { method: 'POST' }));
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
        makeEventListener(document, 'visibilitychange', visibility);
        if (!document.hidden) start();
    });
    onCleanup(stop);

    return (
        <section class="rounded-lg bg-raised p-4 lg:col-span-2">
            <h2 class="mb-4 text-lg font-semibold">Appareils actifs</h2>
            <Notice text={error() || (sessions.error && message(sessions.error))} />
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
                            <Show when={s.SupportsRemoteControl}>
                                <div class="flex space-x-1">
                                    <Show when={s.NowPlayingItem}>
                                        <button type="button" class={flat} data-nav aria-label="Lecture / pause" onClick={() => void playing(s, 'PlayPause')}>
                                            <Icon name={s.PlayState?.IsPaused ? 'play_arrow' : 'pause'} />
                                        </button>
                                        <button type="button" class={flat} data-nav aria-label="Arrêter la lecture" onClick={() => void playing(s, 'Stop')}>
                                            <Icon name="stop" />
                                        </button>
                                    </Show>
                                    <button type="button" class={flat} data-nav aria-label="Envoyer un message" onClick={() => setTarget(s)}>
                                        <Icon name="message" />
                                    </button>
                                </div>
                            </Show>
                        </li>
                    )}
                </For>
            </ul>
            <Show when={target()}>
                {(s) => (
                    <Dialog title="Envoyer un message" onClose={() => setTarget()} footer={<button type="button" class="btn" data-nav onClick={() => setTarget()}>Fermer</button>}>
                        <form
                            class="grid gap-4"
                            onSubmit={(e) => {
                                e.preventDefault();
                                void send(api(`/Sessions/${s().Id}/Message`, { method: 'POST', body: { Header: 'Message', Text: text(), TimeoutMs: 5000 } }));
                                setTarget();
                                setText('');
                            }}
                        >
                            <label class="grid gap-1 text-sm text-muted">
                                Message pour {s().DeviceName}
                                <input class="focusable rounded bg-raised px-3 py-2" required value={text()} onInput={(e) => setText(e.currentTarget.value)} />
                            </label>
                            <button type="submit" class="focusable justify-self-start rounded bg-accent px-4 py-2 font-medium text-accent-on" data-nav>Envoyer</button>
                        </form>
                    </Dialog>
                )}
            </Show>
        </section>
    );
}
