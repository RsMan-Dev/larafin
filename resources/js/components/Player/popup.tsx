import Menu from './Menu';
import type { MenuName } from './Osd';
import type { Stream } from './stream';

const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];

export const label = (s: { DisplayTitle?: string; Index: number }) => s.DisplayTitle ?? `Piste ${s.Index}`;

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
                        onPick: () => props.onAudio(s.Index),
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
                            onPick: () => props.onSubtitle(s.Index),
                        })),
                    ]}
                />
            );
        default:
            return null;
    }
}
