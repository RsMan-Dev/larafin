import { tokenHeader } from '../../../lib/framed';

export type ReaderProps = {
    id: string;
    name: string;
    src: string;
    start: number;
    onProgress: (position: number) => void;
    onClose: () => void;
};

export type Format = 'epub' | 'pdf' | 'cbz' | 'cbr' | 'cb7' | 'cbt';

// Same request as the video player: the XSRF cookie must be echoed in a header.
export const sendProgress = (id: string, position: number, stopped?: boolean, tracks?: { audio_stream_index?: number | null; subtitle_stream_index?: number | null }): Promise<Response> => {
    const body = { position_seconds: Math.floor(position), ...tracks };
    const token = document.cookie.match(/(?:^|; )XSRF-TOKEN=([^;]*)/)?.[1] ?? '';
    return fetch(`/web/items/${id}/progress`, {
        method: 'POST',
        headers: {
            'content-type': 'application/json',
            accept: 'application/json',
            'x-xsrf-token': decodeURIComponent(token),
            ...tokenHeader(),
        },
        body: JSON.stringify(stopped ? { ...body, stopped: true } : body),
    }).then((res) => {
        if (!res.ok) throw new Error(`progress ${res.status}`);
        return res;
    });
};

// Throttled to one request per 5 s: a page turn fires many reports, the server only needs the last one.
export function progressReporter(id: string): { report(position: number): void; stop(position: number): Promise<void> } {
    let sent = -1;
    let next = -1;
    let at = 0;
    let timer: number | undefined;
    let closed = false;
    const flush = () => {
        timer = undefined;
        if (next === sent) return;
        sent = next;
        at = Date.now();
        // A refused report is sent again 5 s later, with the position then.
        sendProgress(id, sent).catch(() => {
            if (closed) return;
            sent = -1;
            timer ??= window.setTimeout(flush, 5000);
        });
    };
    return {
        report(position) {
            const p = Math.floor(position);
            if (p === next) return;
            next = p;
            if (timer === undefined) timer = window.setTimeout(flush, Math.max(0, at + 5000 - Date.now()));
        },
        stop(position) {
            closed = true;
            window.clearTimeout(timer);
            timer = undefined;
            sent = Math.floor(position);
            return sendProgress(id, position, true).then(
                () => undefined,
                () => undefined,
            );
        },
    };
}
