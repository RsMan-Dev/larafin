import { router } from '../lib/inertia';
import { lazy, onCleanup, onMount } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import type { Component } from 'solid-js';
import { progressReporter } from '../components/organisms/Reader/base';
import { keyed } from '../lib/framed';
import type { Format, ReaderProps } from '../components/organisms/Reader/base';

type Props = {
    item: { Id: string; Name: string };
    stream: string;
    format: Format;
    position_seconds: number;
};

// Only the reader for the format is downloaded, like hls.js for the video player.
const comics = lazy(() => import('../components/organisms/Reader/Comics'));
const views: Record<Format, Component<ReaderProps>> = {
    epub: lazy(() => import('../components/organisms/Reader/Epub')),
    pdf: lazy(() => import('../components/organisms/Reader/Pdf')),
    cbz: comics,
    cbr: comics,
    cb7: comics,
    cbt: comics,
};

export default function Reader(props: Props) {
    const reporter = progressReporter(props.item.Id);
    let last = props.position_seconds;
    let stopped: Promise<unknown> | undefined;
    const stop = () => (stopped ??= reporter.stop(last));
    // The page can be closed without going through the Escape key or the bar.
    onMount(() => makeEventListener(window, 'pagehide', () => void stop()));
    onCleanup(() => {
        void stop();
    });
    const View = views[props.format];
    return (
        <div class="fixed inset-0 bg-black text-white">
            <View
                id={props.item.Id}
                name={props.item.Name}
                src={keyed(props.stream)}
                start={props.position_seconds}
                onProgress={(p) => {
                    last = p;
                    reporter.report(p);
                }}
                onClose={() => void stop().finally(() => router.back())}
            />
        </div>
    );
}
