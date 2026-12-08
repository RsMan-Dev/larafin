import { For } from 'solid-js';
import type { Item } from '../../../api/types.gen';
import Dialog from '../../molecules/Dialog';
import Icon from '../../atoms/Icon';
import { t } from '../../../lib/i18n';
import { openLayer } from '../ItemMenu/host';
import { remoteSession, sendCommand, target } from '../../../player/target';

type Stream = NonNullable<Item['MediaStreams']>[number];
type Choice = { index: number; label: string; active: boolean };

const KIND = {
    Audio: { command: 'SetAudioStreamIndex', icon: 'audiotrack', key: 'player.tracks.audio' },
    Subtitle: { command: 'SetSubtitleStreamIndex', icon: 'subtitles', key: 'player.tracks.subtitles' },
} as const;

function Sheet(props: { label: string; choices: Choice[]; onPick: (index?: number) => void }) {
    return (
        <Dialog label={props.label} sheet onClose={() => props.onPick()}>
            <div role="menu" class="py-2">
                <For each={props.choices}>
                    {(c) => (
                        <button
                            type="button"
                            role="menuitemradio"
                            aria-checked={c.active}
                            class="menu-item"
                            data-nav
                            onClick={() => props.onPick(c.index)}
                        >
                            <Icon name={c.active ? 'check' : 'radio_button_unchecked'} size={20} />
                            <span>{c.label}</span>
                        </button>
                    )}
                </For>
            </div>
        </Dialog>
    );
}

/** Audio or subtitle track menu of a remote session; hidden locally and when the target cannot switch tracks. */
export default function Tracks(props: { kind: 'Audio' | 'Subtitle' }) {
    const k = KIND[props.kind];
    const streams = () => ((remoteSession()?.NowPlayingItem?.MediaStreams as Stream[] | undefined) ?? []).filter((s) => s.Type === props.kind);
    const active = () => (props.kind === 'Audio' ? remoteSession()?.PlayState?.AudioStreamIndex : remoteSession()?.PlayState?.SubtitleStreamIndex);
    const choices = (): Choice[] => {
        const list = streams().map((s) => ({ index: s.Index ?? -1, label: s.DisplayTitle ?? s.Language ?? String(s.Index), active: s.Index === active() }));
        return props.kind === 'Subtitle' ? [{ index: -1, label: t('common.none'), active: (active() ?? -1) < 0 }, ...list] : list;
    };
    return (
        <>
            {
        !!target() && !!target()?.supportedCommands.includes(k.command) && streams().length > 1 && (
            <button
                type="button"
                data-nav
                aria-label={t(k.key)}
                title={t(k.key)}
                class="icon big"
                onClick={async () => {
                    const index = await openLayer<number | undefined>((done) => <Sheet label={t(k.key)} choices={choices()} onPick={done} />);
                    if (index !== undefined) await sendCommand(k.command, { Index: index });
                }}
            >
                <Icon name={k.icon} size={24} />
            </button>
        )
            }
        </>
    );
}
