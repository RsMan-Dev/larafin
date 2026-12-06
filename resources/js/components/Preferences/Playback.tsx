import { LANGUAGES } from './common';
import { FieldsForm } from './fields';
import type { Field } from './fields';

const MBPS = [120, 80, 60, 40, 20, 15, 10, 8, 6, 4, 3, 2, 1.5, 1];
const BITRATES: [string, string][] = [['', 'Auto'], ...MBPS.map((m): [string, string] => [String(m * 1e6), `${m} Mb/s`]), ['720000', '720 kb/s'], ['420000', '420 kb/s']];
const MUSIC: [string, string][] = [['', 'Auto'], ['320000', '320 kb/s'], ['256000', '256 kb/s'], ['192000', '192 kb/s'], ['128000', '128 kb/s'], ['96000', '96 kb/s']];
const WIDTHS: [string, string][] = [['', 'Auto'], ['3840', '4K'], ['1920', '1080p'], ['1280', '720p'], ['854', '480p']];
const CHANNELS: [string, string][] = [['-1', 'Auto'], ['2', 'Stéréo'], ['6', '5.1']];
const SKIPS: [string, string][] = [['5000', '5 s'], ['10000', '10 s'], ['15000', '15 s'], ['30000', '30 s'], ['60000', '60 s']];
const ACTIONS: [string, string][] = [['None', 'Rien'], ['AskToSkip', 'Proposer de passer'], ['Skip', 'Passer automatiquement']];
const VIDEO_CODEC: [string, string][] = [['', 'Auto'], ['h264', 'H.264'], ['h265', 'H.265 (HEVC)'], ['av1', 'AV1']];
const AUDIO_CODEC: [string, string][] = [['', 'Auto'], ['aac', 'AAC'], ['ac3', 'AC3'], ['opus', 'Opus'], ['mp3', 'MP3']];
const SEGMENTS: [string, string][] = [['Intro', 'Introduction'], ['Outro', 'Générique'], ['Recap', 'Résumé'], ['Preview', 'Aperçu'], ['Commercial', 'Publicité']];

const FIELDS: Field[] = [
    { key: 'AudioLanguagePreference', where: 'user', type: 'select', heading: 'Réglages audio', label: 'Langue audio préférée', options: LANGUAGES },
    { key: 'PlayDefaultAudioTrack', where: 'user', type: 'check', label: 'Utiliser le flux audio par défaut quelle que soit la langue' },
    { key: 'RememberAudioSelections', where: 'user', type: 'check', label: 'Retenir le choix audio', help: 'Reprend le flux audio de la vidéo précédente de la série.', def: true },
    { key: 'RememberSubtitleSelections', where: 'user', type: 'check', label: 'Retenir le choix de sous-titres', def: true },
    { key: 'allowedAudioChannels', where: 'display', type: 'select', label: 'Canaux audio maximum', options: CHANNELS, def: '-1' },
    { key: 'enableAudioNormalization', where: 'display', type: 'check', label: 'Normaliser le volume audio' },
    { key: 'maxBitrateHome', where: 'local', type: 'select', heading: 'Débit vidéo', label: 'Débit maximal à la maison', options: BITRATES },
    { key: 'maxBitrateInternet', where: 'local', type: 'select', label: 'Débit maximal sur Internet', options: BITRATES },
    { key: 'maxChromecastBitrate', where: 'local', type: 'select', label: 'Débit maximal Chromecast', options: BITRATES },
    { key: 'maxVideoWidth', where: 'local', type: 'select', label: 'Résolution maximale', options: WIDTHS },
    { key: 'maxMusicBitrate', where: 'local', type: 'select', label: 'Qualité de la musique', options: MUSIC },
    { key: 'EnableNextEpisodeAutoPlay', where: 'user', type: 'check', heading: 'Lecture', label: "Lire automatiquement l'épisode suivant" },
    { key: 'enableCinemaMode', where: 'display', type: 'check', label: 'Mode cinéma', help: 'Lance les bandes-annonces et introductions avant le film.' },
    { key: 'enableNextVideoInfoOverlay', where: 'display', type: 'check', label: 'Afficher la superposition « suivant »', def: true },
    { key: 'enableExternalPlayers', where: 'local', type: 'check', label: 'Autoriser les lecteurs externes' },
    { key: 'skipBackLength', where: 'display', type: 'select', label: "Durée du retour en arrière", options: SKIPS, def: '10000' },
    { key: 'skipForwardLength', where: 'display', type: 'select', label: "Durée de l'avance", options: SKIPS, def: '30000' },
    ...SEGMENTS.map(([type, label], i): Field => ({
        key: `segmentTypeAction-${type}`, where: 'display', type: 'select', label, options: ACTIONS, def: type === 'Intro' ? 'AskToSkip' : 'None', heading: i === 0 ? 'Segments de médias' : undefined,
    })),
    { key: 'enableDts', where: 'local', type: 'check', heading: 'Avancé', label: 'Activer DTS (DCA)' },
    { key: 'enableTrueHd', where: 'local', type: 'check', label: 'Activer TrueHD' },
    { key: 'enableHi10p', where: 'local', type: 'check', label: 'Autoriser H.264 Hi10P' },
    { key: 'preferFmp4HlsContainer', where: 'local', type: 'check', label: 'Préférer le conteneur fMP4 pour HLS' },
    { key: 'limitSegmentLength', where: 'local', type: 'check', label: 'Limiter la longueur des segments' },
    { key: 'alwaysRemuxFlac', where: 'local', type: 'check', label: 'Toujours remuxer le FLAC' },
    { key: 'alwaysRemuxMp3', where: 'local', type: 'check', label: 'Toujours remuxer le MP3' },
    { key: 'preferredTranscodeVideoCodec', where: 'local', type: 'select', label: 'Codec vidéo préféré pour le transcodage', options: VIDEO_CODEC },
    { key: 'preferredTranscodeVideoAudioCodec', where: 'local', type: 'select', label: 'Codec audio préféré pour le transcodage', options: AUDIO_CODEC },
];

/** Audio, bitrates, playback behaviour and segment actions; the device-bound ones stay in this browser. */
export default function Playback() {
    return <FieldsForm fields={FIELDS} />;
}
