import Menu from './Menu';
import type { MenuName } from './Osd';
import { SPEEDS } from '../../../player/keys';
import type { Stream } from '../../../player/stream';


export const label = (s: { DisplayTitle?: string; Index?: number | null }) => s.DisplayTitle ?? `Piste ${s.Index}`;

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
                        title="Vitesse"
                        items={SPEEDS.map((s) => ({ label: `${s}x`, active: s === props.speed, onPick: () => props.onRate(s) }))}
                    />
                );
            case 'audio':
                return (
                    <Menu
                        title="Pistes audio"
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
                        title="Sous-titres"
                        items={[
                            { label: 'Aucun', active: props.subtitle === -1, onPick: () => props.onSubtitle(-1) },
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
