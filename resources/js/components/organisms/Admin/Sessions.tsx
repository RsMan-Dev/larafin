import { For, Show, createResource, createSignal, onCleanup, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import { Dashboard_sessions } from '../../../api/apis/Dashboard';
import { Remote_message, Remote_playstate } from '../../../api/apis/Remote';
import type { Session } from '../../../api/types.gen';
import Icon from '../../atoms/Icon';
import Dialog from '../../molecules/Dialog';
import { message } from '../../../lib/errors';
import { t } from '../../../lib/i18n';
import Alert from '../../atoms/Alert';

/** Active devices, refreshed every 10 s while the tab is visible. */
export default function Sessions() {
    const [sessions, { refetch }] = createResource(() => Dashboard_sessions());
    const [target, setTarget] = createSignal<Session>();
    const [text, setText] = createSignal('');
    const [error, setError] = createSignal('');
    const send = (call: Promise<unknown>) => call.then(() => setError(''), (e) => setError(message(e)));
    const playing = (s: Session, command: string) => send(Remote_playstate({ path: { sessionId: s.Id, command } }));
    let timer: number | undefined;
    const start = () => {
        timer ??= window.setInterval(() => void refetch(), 10_000);
    };
    const stop = () => {
        clearInterval(timer);
        timer = undefined;
    };
    onMount(() => {
        makeEventListener(document, 'visibilitychange', () => {
            if (document.hidden) stop();
            else {
                void refetch();
                start();
            }
        });
        if (!document.hidden) start();
    });
    onCleanup(stop);

    return (
        <section class="surface p-4 lg:col-span-2">
            <h2 class="section-title">{t('adminui.sessions.title')}</h2>
            <Alert text={error() || (sessions.error && message(sessions.error))} />
            <ul class="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
                <For each={sessions()} fallback={<li class="text-muted">{t('adminui.sessions.empty')}</li>}>
                    {(s) => (
                        <li class="stack surface p-4">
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
                                            {s.PlayState?.IsPaused && t('adminui.sessions.paused')}
                                        </p>
                                        <div class="h-1 rounded bg-white/10">
                                            <div class="h-1 rounded bg-accent" style={{ width: `${s.NowPlayingItem?.RunTimeTicks ? Math.min(100, ((s.PlayState?.PositionTicks ?? 0) / s.NowPlayingItem.RunTimeTicks) * 100) : 0}%` }} />
                                        </div>
                                    </>
                                )}
                            </Show>
                            {s.SupportsRemoteControl && (
                                <div class="flex space-x-1">
                                    <Show when={s.NowPlayingItem}>
                                        <button type="button" class="icon" data-nav aria-label={t('adminui.sessions.playPause')} onClick={() => void playing(s, 'PlayPause')}>
                                            <Icon name={s.PlayState?.IsPaused ? 'play_arrow' : 'pause'} />
                                        </button>
                                        <button type="button" class="icon" data-nav aria-label={t('adminui.sessions.stop')} onClick={() => void playing(s, 'Stop')}>
                                            <Icon name="stop" />
                                        </button>
                                    </Show>
                                    <button type="button" class="icon" data-nav aria-label={t('adminui.sessions.message')} onClick={() => setTarget(s)}>
                                        <Icon name="message" />
                                    </button>
                                </div>
                            )}
                        </li>
                    )}
                </For>
            </ul>
            <Show when={target()}>
                {(s) => (
                    <Dialog title={t('adminui.sessions.message')} onClose={() => setTarget()} footer={<button type="button" data-nav onClick={() => setTarget()}>{t('common.close')}</button>}>
                        <form
                            class="form-grid"
                            onSubmit={(e) => {
                                e.preventDefault();
                                void send(Remote_message({ path: { sessionId: s().Id }, body: { Header: 'Message', Text: text(), TimeoutMs: 5000 } }));
                                setTarget();
                                setText('');
                            }}
                        >
                            <label class="form-field wide">
                                {t('adminui.sessions.messageFor', { device: s().DeviceName ?? '' })}
                                <input required data-nav value={text()} onInput={(e) => setText(e.currentTarget.value)} />
                            </label>
                            <div class="form-actions">
                                <button type="submit" class="primary" data-nav>{t('adminui.sessions.send')}</button>
                            </div>
                        </form>
                    </Dialog>
                )}
            </Show>
        </section>
    );
}
