import { t } from '../../../lib/i18n';
import { languages } from './common';
import { FieldsForm } from './fields';
import type { Field } from './fields';

const MBPS = [120, 80, 60, 40, 20, 15, 10, 8, 6, 4, 3, 2, 1.5, 1];
const BITRATES = (): [string, string][] => [['', t('prefs.options.auto')], ...MBPS.map((m): [string, string] => [String(m * 1e6), `${m} Mb/s`]), ['720000', '720 kb/s'], ['420000', '420 kb/s']];
const MUSIC = (): [string, string][] => [['', t('prefs.options.auto')], ['320000', '320 kb/s'], ['256000', '256 kb/s'], ['192000', '192 kb/s'], ['128000', '128 kb/s'], ['96000', '96 kb/s']];
const WIDTHS = (): [string, string][] => [['0', t('prefs.options.auto')], ['-1', t('prefs.playback.screenResolution')], ['640', '360p'], ['852', '480p'], ['1280', '720p'], ['1920', '1080p'], ['3840', '4K'], ['7680', '8K']];
const CHANNELS = (): [string, string][] => [['-1', t('prefs.options.auto')], ['2', t('prefs.playback.channels.stereo')], ['6', '5.1']];
const SKIPS: [string, string][] = [['5000', '5 s'], ['10000', '10 s'], ['15000', '15 s'], ['30000', '30 s'], ['60000', '60 s']];
const ACTIONS = (): [string, string][] => [['None', t('prefs.playback.actions.none')], ['AskToSkip', t('prefs.playback.actions.askToSkip')], ['Skip', t('prefs.playback.actions.skip')]];
const VIDEO_CODEC = (): [string, string][] => [['', t('prefs.options.auto')], ['h264', 'H.264'], ['h265', 'H.265 (HEVC)'], ['av1', 'AV1']];
const AUDIO_CODEC = (): [string, string][] => [['', t('prefs.options.auto')], ['aac', 'AAC'], ['ac3', 'AC3'], ['opus', 'Opus'], ['mp3', 'MP3']];
const SEGMENTS: [string, string][] = [['Intro', 'intro'], ['Outro', 'outro'], ['Recap', 'recap'], ['Preview', 'preview'], ['Commercial', 'commercial']];

const fields = (): Field[] => [
    { key: 'AudioLanguagePreference', where: 'user', type: 'select', heading: t('prefs.playback.headings.audio'), label: t('prefs.playback.preferredAudio'), options: languages() },
    { key: 'PlayDefaultAudioTrack', where: 'user', type: 'check', label: t('prefs.playback.defaultAudioTrack') },
    { key: 'RememberAudioSelections', where: 'user', type: 'check', label: t('prefs.playback.rememberAudio'), help: t('prefs.playback.rememberAudioHelp'), def: true },
    { key: 'RememberSubtitleSelections', where: 'user', type: 'check', label: t('prefs.playback.rememberSubtitles'), def: true },
    { key: 'allowedAudioChannels', where: 'display', type: 'select', label: t('prefs.playback.maxAudioChannels'), options: CHANNELS(), def: '-1' },
    { key: 'enableAudioNormalization', where: 'display', type: 'check', label: t('prefs.playback.normalizeAudio') },
    { key: 'maxBitrateHome', where: 'local', type: 'select', heading: t('prefs.playback.headings.bitrate'), label: t('prefs.playback.maxBitrateHome'), options: BITRATES() },
    { key: 'maxBitrateInternet', where: 'local', type: 'select', label: t('prefs.playback.maxBitrateInternet'), options: BITRATES() },
    { key: 'maxChromecastBitrate', where: 'local', type: 'select', label: t('prefs.playback.maxChromecastBitrate'), options: BITRATES() },
    { key: 'maxVideoWidth', where: 'local', type: 'select', label: t('prefs.playback.maxResolution'), options: WIDTHS() },
    { key: 'limitSupportedVideoResolution', where: 'local', type: 'check', label: t('prefs.playback.limitSupportedResolution'), help: t('prefs.playback.limitSupportedResolutionHelp') },
    { key: 'maxMusicBitrate', where: 'local', type: 'select', label: t('prefs.playback.musicQuality'), options: MUSIC() },
    { key: 'EnableNextEpisodeAutoPlay', where: 'user', type: 'check', heading: t('prefs.playback.headings.playback'), label: t('prefs.playback.autoPlayNext') },
    { key: 'enableCinemaMode', where: 'display', type: 'check', label: t('prefs.playback.cinemaMode'), help: t('prefs.playback.cinemaModeHelp') },
    { key: 'enableNextVideoInfoOverlay', where: 'display', type: 'check', label: t('prefs.playback.nextVideoOverlay'), def: true },
    { key: 'enableExternalPlayers', where: 'local', type: 'check', label: t('prefs.playback.externalPlayers') },
    { key: 'skipBackLength', where: 'display', type: 'select', label: t('prefs.playback.skipBack'), options: SKIPS, def: '10000' },
    { key: 'skipForwardLength', where: 'display', type: 'select', label: t('prefs.playback.skipForward'), options: SKIPS, def: '30000' },
    ...SEGMENTS.map(([type, label], i): Field => ({
        key: `segmentTypeAction-${type}`, where: 'display', type: 'select', label: t(`prefs.playback.segments.${label}`), options: ACTIONS(), def: type === 'Intro' ? 'AskToSkip' : 'None', heading: i === 0 ? t('prefs.playback.headings.segments') : undefined,
    })),
    { key: 'enableDts', where: 'local', type: 'check', heading: t('prefs.playback.headings.advanced'), label: t('prefs.playback.enableDts') },
    { key: 'enableTrueHd', where: 'local', type: 'check', label: t('prefs.playback.enableTrueHd') },
    { key: 'enableHi10p', where: 'local', type: 'check', label: t('prefs.playback.allowHi10p') },
    { key: 'preferFmp4HlsContainer', where: 'local', type: 'check', label: t('prefs.playback.preferFmp4'), def: true },
    { key: 'limitSegmentLength', where: 'local', type: 'check', label: t('prefs.playback.limitSegmentLength') },
    { key: 'alwaysRemuxFlac', where: 'local', type: 'check', label: t('prefs.playback.alwaysRemuxFlac') },
    { key: 'alwaysRemuxMp3', where: 'local', type: 'check', label: t('prefs.playback.alwaysRemuxMp3') },
    { key: 'disableVbrAudio', where: 'local', type: 'check', label: t('prefs.playback.disableVbrAudio') },
    { key: 'preferredTranscodeVideoCodec', where: 'local', type: 'select', label: t('prefs.playback.transcodeVideoCodec'), options: VIDEO_CODEC() },
    { key: 'preferredTranscodeVideoAudioCodec', where: 'local', type: 'select', label: t('prefs.playback.transcodeAudioCodec'), options: AUDIO_CODEC() },
];

/** Audio, bitrates, playback behaviour and segment actions; the device-bound ones stay in this browser. */
export default function Playback() {
    return <FieldsForm fields={fields()} />;
}
