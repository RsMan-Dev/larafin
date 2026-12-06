import { Link } from 'inertia-adapter-solid';
import { makeEventListener } from '@solid-primitives/event-listener';
import { makePersisted } from '@solid-primitives/storage';
import { For, Show, createResource, createSignal, onMount } from 'solid-js';
import { userId } from '../../api';
import Icon from '../Icon';
import { listTargets, sendCommand, setTarget, target, type Target } from './target';

// Same look as the header's icon buttons in AppShell (not exported there to avoid an import cycle).
const iconButton = 'focusable mx-1 grid h-[2.35rem] w-[2.35rem] shrink-0 place-items-center rounded-full text-soft transition-colors duration-200 hover:bg-white/10';
const connected = 'focusable mx-1 flex h-[2.35rem] shrink-0 items-center space-x-2 rounded-full px-3 text-accent transition-colors duration-200 hover:bg-white/10';
const row = 'focusable flex w-full items-center rounded-lg px-3 py-2.5 text-left text-sm text-soft hover:bg-white/10';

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

    onMount(() => {
        const key = (e: KeyboardEvent) => e.key === 'Escape' && close();
        makeEventListener(window, 'keydown', key);
    });

    const close = () => (setOpen(false), setAsk(false));
    const pick = (t: Target) => (setTarget(t), close());
    const disconnect = () => (setTarget(null), close());
    const endSession = async () => {
        await sendCommand('EndSession');
        disconnect();
    };
    const toggleAuto = () => {
        setAuto(!auto());
    };

    return (
        <>
            <button
                type="button"
                class={target() ? connected : iconButton}
                data-nav
                title="Diffuser sur l'appareil"
                aria-label="Diffuser sur l'appareil"
                onClick={() => (open() ? close() : setOpen(true))}
            >
                <Icon name={target() ? 'cast_connected' : 'cast'} class={target() ? 'text-accent' : ''} />
                <Show when={target()}>{(t) => <span class="max-sm:hidden max-w-[10rem] truncate text-sm">{t().name}</span>}</Show>
            </button>
            <Show when={open()}>
                <div class="fixed inset-0 z-50" onClick={close} />
                <div class="anim-pop fixed top-[4.5rem] right-4 z-50 w-72 rounded-lg bg-header p-2 shadow-xl" role="menu">
                    <Show when={!target()}>
                        <p class="px-3 py-1 text-xs text-muted">Diffuser sur l'appareil</p>
                        <For each={list()} fallback={<p class="px-3 py-2 text-sm text-muted">Aucun appareil disponible</p>}>
                            {(t) => (
                                <button type="button" class={row} data-nav onClick={() => pick(t)}>
                                    <Icon name="cast" class="mr-3 text-muted" />
                                    <span class="min-w-0 flex-1">
                                        <span class="block truncate">{`${t.name} - ${t.client}`}</span>
                                        <span class="block truncate text-xs text-muted">{t.userName}</span>
                                    </span>
                                </button>
                            )}
                        </For>
                    </Show>
                    <Show when={target()}>
                        {(t) => (
                            <>
                                <p class="truncate px-3 pt-1 text-sm">{t().name}</p>
                                <p class="truncate px-3 pb-1 text-xs text-muted">{t().client}</p>
                                <Show when={t().supportedCommands.includes('DisplayContent')}>
                                    <button type="button" role="menuitemcheckbox" aria-checked={dup()} class={row} data-nav onClick={() => (setDup(!dup()), void sendCommand('DisplayContent'))}>
                                        <Icon name={dup() ? 'check_box' : 'check_box_outline_blank'} class="mr-3 text-muted" />
                                        Dupliquer l'affichage
                                    </button>
                                </Show>
                                <button type="button" role="menuitemcheckbox" aria-checked={auto()} class={row} data-nav onClick={toggleAuto}>
                                    <Icon name={auto() ? 'check_box' : 'check_box_outline_blank'} class="mr-3 text-muted" />
                                    Diffusion automatique
                                </button>
                                <Link href="/web/queue" class={row} data-nav onClick={close}>
                                    <Icon name="settings_remote" class="mr-3 text-muted" />
                                    Télécommande
                                </Link>
                                <Show
                                    when={ask()}
                                    fallback={
                                        <button
                                            type="button"
                                            class={row}
                                            data-nav
                                            onClick={() => (t().supportedCommands.includes('EndSession') ? setAsk(true) : disconnect())}
                                        >
                                            <Icon name="link_off" class="mr-3 text-muted" />
                                            Déconnecter
                                        </button>
                                    }
                                >
                                    <p class="px-3 pt-2 text-sm">Terminer la session sur cet appareil ?</p>
                                    <div class="flex space-x-2 px-3 pb-1">
                                        <button type="button" class={row} data-nav onClick={() => void endSession()}>Oui</button>
                                        <button type="button" class={row} data-nav onClick={() => setAsk(false)}>Non</button>
                                    </div>
                                </Show>
                            </>
                        )}
                    </Show>
                </div>
            </Show>
        </>
    );
}
