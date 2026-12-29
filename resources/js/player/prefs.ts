import { userId } from '../lib/api';
import { MediaSegments_index } from '../api/apis/MediaSegments';
import { loadDisplay } from '../components/organisms/Preferences/common';
import { localPref } from '../lib/prefs';
import type { Settings } from './profile';

/** Writes a browser-local setting, under the same key as `localPref` reads. */
export const setLocalPref = (key: string, value: string) => localStorage.setItem(`larafin-${userId()}-${key}`, value);

export type Segment = { Id?: string; Type: string; StartTicks: number; EndTicks: number };

/** The user's display preferences (custom values). */
export const customPrefs = () =>
    loadDisplay().then(
        (d) => d.CustomPrefs ?? {},
        () => ({}),
    );

/** Skip action for a segment type: None, AskToSkip or Skip. */
export const segmentAction = (prefs: Record<string, string>, type: string) =>
    prefs[`segmentTypeAction-${type}`] ?? (type === 'Intro' ? 'AskToSkip' : 'None');

export const loadSegments = (id: string) =>
    MediaSegments_index({ path: { itemId: id } }).then((r) => r.Items, () => []);

const SHADOWS: Record<string, string> = {
    none: 'none',
    raised: '0 1px 2px #000, 0 2px 3px #000',
    depressed: '0 -1px 1px #000',
    uniform: '1px 0 #000, -1px 0 #000, 0 1px #000, 0 -1px #000',
};

/** CSS of the video's text cues from the subtitle style settings. */
export function cueCss(p: Record<string, string>): string {
    const pos = Number(p.subtitleVerticalPosition ?? 10) || 0;
    return `video::cue{font-size:${Number(p.subtitleTextSize ?? 1) * 1.25}rem;font-weight:${p.subtitleTextWeight ?? 'normal'};` +
        `${p.subtitleFont ? `font-family:${p.subtitleFont};` : ''}color:${p.subtitleTextColor ?? '#fff'};` +
        `background-color:${p.subtitleTextBackground ?? '#000'};text-shadow:${SHADOWS[p.subtitleShadow ?? 'none'] ?? 'none'}}` +
        `video::-webkit-media-text-track-container{bottom:${pos}%}`;
}

/** Max streaming bitrate this browser allows (0 = no limit), as set in the playback preferences. */
export const maxBitrate = (): number => Number(localPref('maxBitrateHome')) || 0;
const flag = (key: string, def = false) => (localPref(key) ? localPref(key) === 'true' : def);

/** The settings jellyfin-web's device profile reads, from this browser and the user's display preferences. */
export async function playbackSettings(runTicks?: number | null): Promise<Settings> {
    const shown = Number(localPref('maxVideoWidth')) || 0;
    // Unlike jellyfin-web, which says nothing unless the user picks a size: no picture is encoded larger than the screen.
    const screenMax = Math.floor(Math.max(screen.width, screen.height) * devicePixelRatio);
    return {
        dts: flag('enableDts'), trueHd: flag('enableTrueHd'), hi10p: flag('enableHi10p'), fmp4: flag('preferFmp4HlsContainer', true),
        limitSegment: flag('limitSegmentLength'), remuxFlac: flag('alwaysRemuxFlac'), remuxMp3: flag('alwaysRemuxMp3'), noVbr: flag('disableVbrAudio'),
        pgs: flag('enablePgsRendering', true), burnIn: localPref('subtitleBurnIn'),
        channels: Number(((await customPrefs()) as Record<string, string | null>).allowedAudioChannels) || 0,
        width: shown > 0 ? shown : screenMax, limitRes: flag('limitSupportedVideoResolution'),
        preferVideo: localPref('preferredTranscodeVideoCodec'), preferAudio: localPref('preferredTranscodeVideoAudioCodec'), runTicks,
    };
}
