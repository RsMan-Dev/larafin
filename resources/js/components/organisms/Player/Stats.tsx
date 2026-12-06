import { For, createSignal, onCleanup } from 'solid-js';
import type { BaseItem } from '../../../types';

type Stream = {
    Type: string;
    Index: number;
    Codec?: string;
    Profile?: string;
    Width?: number;
    Height?: number;
    BitRate?: number;
    Channels?: number;
    SampleRate?: number;
    VideoRangeType?: string;
    RealFrameRate?: number;
    AverageFrameRate?: number;
    IsDefault?: boolean;
};

type Row = [string, string];
type Section = { title: string; rows: Row[] };

const rate = (bps?: number) => (bps ? (bps >= 1e6 ? `${(bps / 1e6).toFixed(1)} Mbps` : `${Math.round(bps / 1e3)} kbps`) : undefined);
const size = (bytes?: number) => (bytes ? (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(2)} Go` : `${Math.round(bytes / 1e6)} Mo`) : undefined);
// Keeps only the fields the item defines, as jellyfin-web does.
const shown = (rows: [string, unknown][]) =>
    rows.filter(([, v]) => v !== undefined && v !== null && v !== '').map(([k, v]) => [k, String(v)] as Row);

export default function Stats(props: { video: HTMLVideoElement; item: BaseItem | null; url: string; onClose: () => void }) {
    const [tick, setTick] = createSignal(0);
    const timer = setInterval(() => setTick((n) => n + 1), 1000);
    onCleanup(() => clearInterval(timer));

    const ahead = () => {
        const { buffered, currentTime } = props.video;
        let seconds = 0;
        for (let i = 0; i < buffered.length; i++) {
            if (buffered.start(i) <= currentTime && currentTime <= buffered.end(i)) seconds = buffered.end(i) - currentTime;
        }
        return seconds;
    };

    const sections = (): Section[] => {
        tick();
        const { video, item } = props;
        const query = new URLSearchParams(props.url.split('?')[1] ?? '');
        const transcoding = props.url.includes('.m3u8');
        const quality = video.getVideoPlaybackQuality?.();
        const streams = (item?.MediaStreams ?? []) as Stream[];
        // The server puts size and bitrate on the media source, not on the item.
        const source = (item?.MediaSources?.[0] ?? {}) as { Size?: number; Bitrate?: number };
        const v = streams.find((s) => s.Type === 'Video');
        const wantedAudio = query.get('AudioStreamIndex');
        const a =
            streams.find((s) => s.Type === 'Audio' && (wantedAudio !== null ? String(s.Index) === wantedAudio : s.IsDefault)) ??
            streams.find((s) => s.Type === 'Audio');
        const fps = v?.RealFrameRate ?? v?.AverageFrameRate;
        const cap = query.get('VideoBitRate');
        const reasons = [
            (cap || query.get('MaxWidth')) && 'Débit ou taille limités',
            (wantedAudio || query.get('SubtitleStreamIndex')) && 'Piste audio ou sous-titre incrustés',
        ].filter(Boolean);

        const play: Row[] = shown([
            ['Méthode', transcoding ? 'Transcodage' : 'Lecture directe'],
            ['Lecteur', 'Navigateur'],
            ['Résolution lue', `${video.videoWidth} x ${video.videoHeight}`],
            ['Images perdues', quality?.droppedVideoFrames],
            ['Tampon', `${ahead().toFixed(1)} s`],
            ['Vitesse', `${video.playbackRate}×`],
        ]);
        const origin: Row[] = shown([
            ['Conteneur', item?.Container],
            ['Taille', size(source.Size)],
            ['Débit total', rate(source.Bitrate)],
            ['Codec vidéo', v?.Codec],
            ['Profil vidéo', v?.Profile],
            ['Résolution', v?.Width ? `${v.Width} x ${v.Height}` : undefined],
            ['Débit vidéo', rate(v?.BitRate)],
            ['Plage dynamique', v?.VideoRangeType],
            ['Images/s', fps ? Math.round(fps * 100) / 100 : undefined],
            ['Codec audio', a?.Codec],
            ['Canaux', a?.Channels],
            ['Fréquence', a?.SampleRate ? `${a.SampleRate / 1000} kHz` : undefined],
            ['Débit audio', rate(a?.BitRate)],
        ]);
        const sections: Section[] = [
            { title: 'Lecture', rows: play },
            { title: "Média d'origine", rows: origin },
        ];
        if (transcoding)
            sections.push({
                title: 'Transcodage',
                rows: shown([
                    ['Plafond de débit', rate(Number(cap))],
                    ['Largeur max', query.get('MaxWidth') && `${query.get('MaxWidth')} px`],
                    ['Raison', reasons.join(', ')],
                ]),
            });
        return sections;
    };

    return (
        <div class="popover absolute left-4 top-20 max-h-[70vh] max-w-[22rem] overflow-y-auto">
            <For each={sections()}>
                {(s) => (
                    <section>
                        <h3 class="label px-4 pt-4">{s.title}</h3>
                        <dl>
                            <For each={s.rows}>
                                {([k, v]) => (
                                    <div class="flex justify-between space-x-4 px-3 py-1">
                                        <dt class="text-soft">{k}</dt>
                                        <dd>{v}</dd>
                                    </div>
                                )}
                            </For>
                        </dl>
                    </section>
                )}
            </For>
            <button type="button" data-nav aria-label="Fermer" class="bare focusable mt-2 h-12 w-full rounded px-3 hover:bg-white/10" onClick={() => props.onClose()}>
                Fermer
            </button>
        </div>
    );
}
