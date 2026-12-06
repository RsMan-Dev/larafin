import { createEffect, createSignal, on, onCleanup, onMount, Show } from 'solid-js';
import { makeEventListener } from '@solid-primitives/event-listener';
import Bar from './Bar';
import Icon from '../Icon';
import Pager from './Pager';
import { localPref } from '../Preferences/fields';
import { userId } from '../../api';
import type { ReaderProps } from './base';

// Same extensions and image types as jellyfin-web's comicsPlayer.
const IMAGE_FORMATS = ['jpg', 'jpeg', 'jpe', 'jif', 'jfif', 'jfi', 'png', 'avif', 'gif', 'bmp', 'dib', 'tiff', 'tif', 'webp'];
const button = 'focusable flex h-12 w-12 max-sm:h-10 max-sm:w-10 shrink-0 items-center justify-center rounded-full hover:bg-white/10';

export default function Comics(props: ReaderProps) {
    const key = (name: string) => `comics.${props.id}.${name}`;
    const [status, setStatus] = createSignal<'loading' | 'ready' | 'error'>('loading');
    const [urls, setUrls] = createSignal<string[]>([]);
    const [index, setIndex] = createSignal(0);
    const [rtl, setRtl] = createSignal(localPref(key('rtl'), 'ltr') === 'rtl');
    const [perView, setPerView] = createSignal<1 | 2>(localPref(key('pages'), '1') === '2' ? 2 : 1);
    let alive = true;

    // localPref has no setter: the key prefix is rebuilt here, as in Library/viewSettings.
    const save = (name: string, value: string) => localStorage.setItem(`larafin-${userId()}-${key(name)}`, value);

    const load = async () => {
        const { Archive } = await import('libarchive.js');
        Archive.init({ workerUrl: '/libraries/worker-bundle.js' });
        const res = await fetch(props.src, { credentials: 'same-origin' });
        if (!res.ok) throw new Error(String(res.status));
        const archive = await Archive.open(new File([await res.blob()], 'comic'));
        await archive.extractFiles();
        const files = (await archive.getFilesArray()).filter((e) => {
            const name: string = e.file.name;
            const dot = name.lastIndexOf('.');
            return dot !== -1 && IMAGE_FORMATS.includes(name.slice(dot + 1).toLowerCase());
        });
        files.sort((a, b) => a.file.name.localeCompare(b.file.name, undefined, { numeric: true }));
        if (!files.length) throw new Error('no page');
        const pages: string[] = files.map((e) => URL.createObjectURL(e.file));
        // the reader may have been closed while the archive was extracting
        if (!alive) return pages.forEach((u) => URL.revokeObjectURL(u));
        setUrls(pages);
        setIndex(Math.min(Math.max(0, props.start || 0), pages.length - 1));
        setStatus('ready');
    };

    const onKey = (e: KeyboardEvent) => {
        if (e.key === 'Escape') props.onClose();
    };
    onMount(() => {
        makeEventListener(document, 'keydown', onKey);
        load().catch(() => setStatus('error'));
    });
    onCleanup(() => {
        alive = false;
        urls().forEach((u) => URL.revokeObjectURL(u));
    });
    createEffect(on(index, (i) => props.onProgress(i), { defer: true }));

    const toggleRtl = () => {
        setRtl(!rtl());
        save('rtl', rtl() ? 'rtl' : 'ltr');
    };
    const togglePages = () => {
        const n = perView() === 1 ? 2 : 1;
        setPerView(n);
        save('pages', String(n));
    };

    return (
        <div class="fixed inset-0 bg-black text-white">
            <Bar title={props.name} onClose={props.onClose}>
                <Show when={status() === 'ready'}>
                    <span class="shrink-0 tabular-nums">{index() + 1} / {urls().length}</span>
                    <button type="button" data-nav class={button} aria-label="Lecture de droite à gauche" aria-pressed={rtl()} onClick={toggleRtl}>
                        <Icon name="swap_horiz" />
                    </button>
                    <button type="button" data-nav class={button} aria-label="Double page" aria-pressed={perView() === 2} onClick={togglePages}>
                        <Icon name={perView() === 2 ? 'devices_fold' : 'import_contacts'} />
                    </button>
                </Show>
            </Bar>
            <Show
                when={status() === 'ready'}
                fallback={<p class="grid h-full place-items-center text-lg">{status() === 'error' ? 'Archive illisible' : "Chargement de l'archive…"}</p>}
            >
                <Pager
                    items={urls()}
                    index={index()}
                    onIndex={setIndex}
                    perView={perView()}
                    rtl={rtl()}
                    render={(url, i) => <img src={url} alt={`Page ${i + 1}`} class="max-h-full max-w-full object-contain" />}
                />
            </Show>
        </div>
    );
}
