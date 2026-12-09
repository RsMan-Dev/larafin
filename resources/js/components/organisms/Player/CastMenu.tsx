import { Link } from '../../../lib/inertia';
import { makeEventListener } from '@solid-primitives/event-listener';
import { makePersisted } from '@solid-primitives/storage';
import { For, Show, createEffect, createResource, createSignal, onMount } from 'solid-js';
import { userId } from '../../../lib/api';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { listTargets, sendCommand, setTarget, target, type Target } from '../../../player/target';

// Same look as the header's icon buttons in AppShell (not exported there to avoid an import cycle).
const connected = 'bare focusable mx-1 flex h-[2.35rem] shrink-0 items-center space-x-2 rounded-full px-3 text-accent transition-colors duration-200 hover:bg-white/10';

/** Header button choosing the device the playback is sent to, and the menu of the active device. */
export default function CastMenu() {
    const [open, setOpen] = createSignal(false);
    const [ask, setAsk] = createSignal(false);
    const [dup, setDup] = createSignal(false);
    const [auto, setAuto] = makePersisted(createSignal(false), {
        name: `larafin-${userId()}-autoCast`,
        serialize: String,
        deserialize: (raw) => raw === 'true',
    });
    const [list] = createResource(() => open() && !target(), (go) => (go ? listTargets().catch(() => [] as Target[]) : []));

    onMount(() => makeEventListener(window, 'keydown', (e: KeyboardEvent) => e.key === 'Escape' && close()));
    let menu: HTMLDivElement | undefined;
    createEffect(() => open() && queueMicrotask(() => menu?.querySelector<HTMLElement>('[data-nav]')?.focus()));

    const close = () => (setOpen(false), setAsk(false));
    const disconnect = () => (setTarget(null), close());

    return (
        <>
            <button
                type="button"
                class={target() ? connected : 'icon mx-1 h-[2.35rem] w-[2.35rem]'}
                data-nav
                title={t('player.cast.title')}
                aria-label={t('player.cast.title')}
                onClick={() => (open() ? close() : setOpen(true))}
            >
                <Icon name={target() ? 'cast_connected' : 'cast'} class={target() ? 'text-accent' : ''} />
                <Show when={target()}>{(d) => <span class="max-sm:hidden max-w-[10rem] truncate text-sm">{d().name}</span>}</Show>
            </button>
            {open() && (
                <>
                    <button type="button" tabIndex={-1} aria-label={t('common.close')} class="bare fixed inset-0 z-50" onClick={close} />
                    <div ref={(el) => (menu = el)} class="popover anim-pop fixed top-[4.5rem] right-4 z-50 w-72" role="menu">
                        {!target() && (
                            <>
                                <p class="label px-4 pt-4">{t('player.cast.title')}</p>
                                <For each={list()} fallback={<p class="px-3 py-2 text-sm text-muted">{t('player.cast.none')}</p>}>
                                    {(d) => (
                                        <button type="button" class="menu-item" data-nav onClick={() => (setTarget(d), close())}>
                                            <Icon name="cast" class="mr-3 text-muted" />
                                            <span class="min-w-0 flex-1">
                                                <span class="block truncate">{`${d.name} - ${d.client}`}</span>
                                                <span class="block truncate text-xs text-muted">{d.userName}</span>
                                            </span>
                                        </button>
                                    )}
                                </For>
                            </>
                        )}
                        <Show when={target()}>
                            {(d) => (
                                <>
                                    <p class="truncate px-3 pt-1 text-sm">{d().name}</p>
                                    <p class="truncate px-3 pb-1 text-xs text-muted">{d().client}</p>
                                    {d().supportedCommands.includes('DisplayContent') && (
                                        <button type="button" role="menuitemcheckbox" aria-checked={dup()} class="menu-item" data-nav onClick={() => (setDup(!dup()), void sendCommand('DisplayContent'))}>
                                            <Icon name={dup() ? 'check_box' : 'check_box_outline_blank'} class="mr-3 text-muted" />
                                            {t('player.cast.duplicate')}
                                        </button>
                                    )}
                                    <button type="button" role="menuitemcheckbox" aria-checked={auto()} class="menu-item" data-nav onClick={() => setAuto(!auto())}>
                                        <Icon name={auto() ? 'check_box' : 'check_box_outline_blank'} class="mr-3 text-muted" />
                                        {t('player.cast.auto')}
                                    </button>
                                    <Link href="/web/queue" class="menu-item" data-nav onClick={close}>
                                        <Icon name="settings_remote" class="mr-3 text-muted" />
                                        {t('player.cast.remote')}
                                    </Link>
                                    {ask() ? (
                                        <>
                                            <p class="px-3 pt-2 text-sm">{t('player.cast.endAsk')}</p>
                                            <div class="flex space-x-2 px-3 pb-1">
                                                <button type="button" class="menu-item" data-nav onClick={() => void sendCommand('EndSession').then(disconnect)}>{t('common.yes')}</button>
                                                <button type="button" class="menu-item" data-nav onClick={() => setAsk(false)}>{t('common.no')}</button>
                                            </div>
                                        </>
                                    ) : (
                                        <button
                                            type="button"
                                            class="menu-item"
                                            data-nav
                                            onClick={() => (d().supportedCommands.includes('EndSession') ? setAsk(true) : disconnect())}
                                        >
                                            <Icon name="link_off" class="mr-3 text-muted" />
                                            {t('player.cast.disconnect')}
                                        </button>
                                    )}
                                </>
                            )}
                        </Show>
                    </div>
                </>
            )}
        </>
    );
}
