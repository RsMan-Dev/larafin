import Menu from './Menu';
import type { MenuName } from './Osd';
import { SPEEDS } from '../../../player/keys';
import type { Stream } from '../../../player/stream';
import { t } from '../../../lib/i18n';


export const label = (s: { DisplayTitle?: string; Index?: number | null }) => s.DisplayTitle ?? t('player.tracks.track', { index: String(s.Index) });

type PopupProps = {
    menu: MenuName | null;
    speed: number;
    audio: number | null;
    subtitle: number;
    tracks: (type: string) => Stream[];
    onRate: (rate: number) => void;
    onAudio: (index: number) => void;
    onSubtitle: (index: number) => void;
};

export default function Popup(props: PopupProps) {
    const tracks = props.tracks;
    // A component body runs once: the switch must be re-read when the open menu changes.
    return <>{view()}</>;

    function view() {
        switch (props.menu) {
            case 'speed':
                return (
                    <Menu
                        title={t('player.menu.speed')}
                        items={SPEEDS.map((s) => ({ label: `${s}x`, active: s === props.speed, onPick: () => props.onRate(s) }))}
                    />
                );
            case 'audio':
                return (
                    <Menu
                        title={t('player.controls.audioTracks')}
                        items={tracks('Audio').map((s) => ({
                            label: label(s),
                            active: s.Index === props.audio,
                            onPick: () => s.Index != null && props.onAudio(s.Index),
                        }))}
                    />
                );
            case 'subtitle':
                return (
                    <Menu
                        title={t('player.controls.subtitles')}
                        items={[
                            { label: t('common.none'), active: props.subtitle === -1, onPick: () => props.onSubtitle(-1) },
                            ...tracks('Subtitle').map((s) => ({
                                label: label(s),
                                active: s.Index === props.subtitle,
                                onPick: () => s.Index != null && props.onSubtitle(s.Index),
                            })),
                        ]}
                    />
                );
            default:
                return null;
        }
    }
}
