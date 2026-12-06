import { createResource, For, Show } from 'solid-js';
import { api, userId } from '../../api';
import type { BaseItem } from '../../types';
import { openLayer } from './host';
import { BTN, Dialog } from './ui';

type Stream = Record<string, unknown> & { Type: string; Index: number };
type Source = { Name?: string; Path?: string; Container?: string; Size?: number; Bitrate?: number; MediaStreams?: Stream[] };

const SHOWN = ['Codec', 'Profile', 'Level', 'Language', 'Title', 'Width', 'Height', 'AspectRatio', 'BitRate', 'BitDepth', 'VideoRange', 'VideoRangeType', 'ColorSpace', 'ColorTransfer', 'ColorPrimaries', 'DvProfile', 'RealFrameRate', 'Channels', 'ChannelLayout', 'SampleRate', 'PixelFormat', 'IsInterlaced', 'IsDefault', 'IsForced', 'IsExternal', 'RefFrames', 'NalLengthSize'];

const label = (key: string) => key.replace(/([a-z])([A-Z])/g, '$1 $2');
const rows = (o: Record<string, unknown>, keys: string[]) => keys.filter((k) => o[k] != null && o[k] !== '').map((k) => [label(k), String(o[k])] as const);

/** Full media info (container, every stream) of the item's sources. */
export function showMediaInfo(item: BaseItem): Promise<void> {
    return openLayer<void>((done) => {
        const [sources] = createResource(() =>
            api<{ MediaSources?: Source[] }>(`/Items/${item.Id}`, { query: { userId: userId() } }).then((r) => r.MediaSources ?? []),
        );
        const copy = (s: Source) => void navigator.clipboard.writeText(JSON.stringify(s, null, 2)).catch(() => undefined);
        return (
            <Dialog title={item.Name} onClose={() => done()} footer={<button type="button" class={BTN} data-nav onClick={() => done()}>Fermer</button>}>
                <div class="grid max-h-[65vh] gap-4 overflow-y-auto text-sm">
                    <For each={sources()}>
                        {(s) => (
                            <div class="grid gap-2">
                                <Table title={s.Name ?? 'Source'} rows={[...rows(s, ['Path', 'Container', 'Size', 'Bitrate'])]} />
                                <For each={s.MediaStreams}>
                                    {(st) => <Table title={`${st.Type} #${st.Index}`} rows={[...rows(st, SHOWN)]} />}
                                </For>
                                <button type="button" class={`${BTN} justify-self-start`} data-nav onClick={() => copy(s)}>Copier</button>
                            </div>
                        )}
                    </For>
                    <Show when={sources()?.length === 0}>
                        <p class="text-muted">Aucune information.</p>
                    </Show>
                </div>
            </Dialog>
        );
    });
}

function Table(props: { title: string; rows: (readonly [string, string])[] }) {
    return (
        <dl class="grid grid-cols-[9rem_1fr] gap-x-3 break-all">
            <dt class="col-span-2 font-semibold">{props.title}</dt>
            <For each={props.rows}>
                {([k, v]) => (
                    <>
                        <dt class="text-muted">{k}</dt>
                        <dd>{v}</dd>
                    </>
                )}
            </For>
        </dl>
    );
}
