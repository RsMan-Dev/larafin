import { Attachments_fonts } from '../api/apis/Attachments';
import { authToken } from '../lib/api';

export type SubKind = 'ass' | 'pgs' | 'text';
export type SubStream = { Index?: number | null; Codec?: string | null; IsTextSubtitleStream?: boolean };
export type Attachment = { MimeType?: string; DeliveryUrl?: string };
type Aspect = 'contain' | 'cover' | 'fill';
type Renderer = { dispose(): void; timeOffset: number; aspectRatio?: Aspect };

const ASS_CODECS = ['ass', 'ssa'];
const PGS_CODECS = ['pgssub', 'pgs', 'hdmv_pgs_subtitle'];

/** Image subtitles other than PGS (dvdsub, dvbsub, vobsub) stay burned in by the HLS transcode. */
export function kindOf(stream: { Codec?: string | null; IsTextSubtitleStream?: boolean }): SubKind | 'burn' {
    const codec = (stream.Codec ?? '').toLowerCase();
    if (ASS_CODECS.includes(codec)) return 'ass';
    if (PGS_CODECS.includes(codec)) return 'pgs';
    return stream.IsTextSubtitleStream ? 'text' : 'burn';
}

/** Fonts embedded in the file, then the server's fallback fonts; a missing fallback list is not an error. */
async function fontsOf(attachments: Attachment[]) {
    const own = attachments
        .filter((a) => a.DeliveryUrl && /font|opentype|truetype/i.test(a.MimeType ?? ''))
        .map((a) => `${a.DeliveryUrl}?ApiKey=${encodeURIComponent(authToken())}`);
    const system = await Attachments_fonts().catch(() => []);
    return [...own, ...system.map((f) => `/FallbackFont/Fonts/${f.Name}?ApiKey=${encodeURIComponent(authToken())}`)];
}

export function createSubs(video: HTMLVideoElement, itemId: string, onError: () => void) {
    let active: Renderer | undefined;
    let shown: SubStream | undefined;
    let aspect: Aspect = 'contain';
    let offset = 0;
    // Bumped on every hide: a late load or error from a replaced renderer must do nothing.
    let seq = 0;

    const hide = () => {
        seq++;
        active?.dispose();
        active = undefined;
        shown = undefined;
    };

    const show = (stream?: SubStream, attachments: Attachment[] = []) => {
        if (stream === shown) return;
        hide();
        shown = stream;
        offset = 0;
        const kind = stream && kindOf(stream);
        if (!stream || kind === 'text' || kind === 'burn') return;
        const my = seq;
        const fail = () => {
            if (my !== seq) return;
            hide();
            onError();
        };
        if (typeof Worker === 'undefined') return fail();
        const base = `/videos/${itemId}/${itemId}/subtitles/${stream.Index}/stream`;
        const key = `?ApiKey=${encodeURIComponent(authToken())}`;

        if (kind === 'ass') {
            void fontsOf(attachments)
                .then(async (fonts) => {
                    // The package ships no .d.ts; its options are the ones listed above.
                    // @ts-expect-error untyped package
                    const { default: Octopus } = await import('@jellyfin/libass-wasm');
                    if (my !== seq) return;
                    active = new Octopus({
                        video,
                        subUrl: `${base}.ass${key}`,
                        fonts,
                        // A URL here: the worker loads it, and dies when it is missing.
                        fallbackFont: '/libraries/default.woff2',
                        workerUrl: '/libraries/subtitles-octopus-worker.js',
                        legacyWorkerUrl: '/libraries/subtitles-octopus-worker-legacy.js',
                        renderMode: 'wasm-blend',
                        libassMemoryLimit: 40,
                        libassGlyphLimit: 40,
                        prescaleFactor: 0.8,
                        prescaleHeightLimit: 1080,
                        maxRenderHeight: 2160,
                        renderAhead: 90,
                        timeOffset: offset,
                        onError: fail,
                    });
                })
                .catch(fail);
            return;
        }

        // shortcut: libpgs reports a missing worker nowhere, so probe it first, to fall back to burn-in. Upgrade: when libpgs exposes worker errors.
        const workerUrl = '/libraries/libpgs.worker.js';
        void fetch(workerUrl, { method: 'HEAD' })
            .then(async (res) => {
                if (!res.ok) throw new Error(workerUrl);
                const { PgsRenderer } = await import('libpgs');
                if (my !== seq) return;
                active = new PgsRenderer({ video, subUrl: `${base}.sup${key}`, workerUrl, timeOffset: offset, aspectRatio: aspect });
            })
            .catch(fail);
    };

    const setOffset = (sec: number) => {
        offset = sec;
        if (active) active.timeOffset = sec;
    };
    const setAspect = (id: string) => {
        aspect = id === 'cover' || id === 'fill' ? id : 'contain';
        if (active) active.aspectRatio = aspect;
    };

    return { show, hide, setOffset, setAspect, dispose: hide };
}
