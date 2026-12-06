import { For, Show, onCleanup, onMount } from 'solid-js';
import type { BaseItem } from '../../types';
import Icon from '../Icon';
import { openLayer } from '../ItemMenu/host';
import { remoteSession, sendCommand, target } from './target';

type Stream = NonNullable<BaseItem['MediaStreams']>[number];
type Choice = { index: number; label: string; active: boolean };

const KIND = {
    Audio: { command: 'SetAudioStreamIndex', icon: 'audiotrack', label: 'Audio' },
    Subtitle: { command: 'SetSubtitleStreamIndex', icon: 'subtitles', label: 'Sous-titres' },
} as const;

const button =
    'focusable flex h-12 w-12 max-sm:h-10 max-sm:w-10 shrink-0 items-center justify-center rounded-full hover:bg-white/10';

function Sheet(props: { label: string; choices: Choice[]; onPick: (index?: number) => void }) {
    let root!: HTMLDivElement;
    const escape = (e: KeyboardEvent) => e.key === 'Escape' && props.onPick();
    onMount(() => {
        document.addEventListener('keydown', escape);
        root.querySelector<HTMLElement>('button')?.focus();
    });
    onCleanup(() => document.removeEventListener('keydown', escape));
    return (
        <div class="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4" onClick={() => props.onPick()}>
            <div
                ref={root}
                role="menu"
                aria-label={props.label}
                class="anim-pop max-h-[85vh] w-full max-w-sm overflow-y-auto rounded-lg bg-panel py-2 shadow-xl"
                onClick={(e) => e.stopPropagation()}
            >
                <For each={props.choices}>
                    {(c) => (
                        <button
                            type="button"
                            role="menuitemradio"
                            aria-checked={c.active}
                            class={`focusable flex w-full items-center space-x-3 px-4 py-2 text-left text-sm hover:bg-white/10 ${c.active ? 'text-accent' : 'text-soft'}`}
                            data-nav
                            onClick={() => props.onPick(c.index)}
                        >
                            <Icon name={c.active ? 'check' : 'radio_button_unchecked'} size={20} />
                            <span>{c.label}</span>
                        </button>
                    )}
                </For>
            </div>
        </div>
    );
}

/** Audio or subtitle track menu of a remote session; hidden locally and when the target cannot switch tracks. */
export default function Tracks(props: { kind: 'Audio' | 'Subtitle' }) {
    const k = KIND[props.kind];
    const streams = () => ((remoteSession()?.NowPlayingItem?.MediaStreams as Stream[] | undefined) ?? []).filter((s) => s.Type === props.kind);
    const active = () => (props.kind === 'Audio' ? remoteSession()?.PlayState?.AudioStreamIndex : remoteSession()?.PlayState?.SubtitleStreamIndex);
    const choices = (): Choice[] => {
        const list = streams().map((s) => ({ index: s.Index, label: s.DisplayTitle ?? s.Language ?? String(s.Index), active: s.Index === active() }));
        return props.kind === 'Subtitle' ? [{ index: -1, label: 'Aucun', active: (active() ?? -1) < 0 }, ...list] : list;
    };
    const show = () => !!target() && !!target()?.supportedCommands.includes(k.command) && streams().length > 1;
    const open = async () => {
        const index = await openLayer<number | undefined>((done) => <Sheet label={k.label} choices={choices()} onPick={done} />);
        if (index !== undefined) await sendCommand(k.command, { Index: index });
    };
    return (
        <Show when={show()}>
            <button type="button" data-nav aria-label={k.label} title={k.label} class={button} onClick={open}>
                <Icon name={k.icon} size={24} />
            </button>
        </Show>
    );
}
