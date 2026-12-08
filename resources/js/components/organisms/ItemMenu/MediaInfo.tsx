import { copyText } from '../../../lib/files';
import { createResource, For } from 'solid-js';
import { Items_show } from '../../../api/apis/Items';
import type { MediaStreamJson } from '../../../api/types.gen';
import type { Entry } from '../../../lib/items';
import { openLayer } from './host';
import Dialog from '../../molecules/Dialog';
import { t } from '../../../lib/i18n';

const SHOWN = ['Codec', 'Profile', 'Level', 'Language', 'Title', 'Width', 'Height', 'AspectRatio', 'BitRate', 'BitDepth', 'VideoRange', 'VideoRangeType', 'ColorSpace', 'ColorTransfer', 'ColorPrimaries', 'DvProfile', 'RealFrameRate', 'Channels', 'ChannelLayout', 'SampleRate', 'PixelFormat', 'IsInterlaced', 'IsDefault', 'IsForced', 'IsExternal', 'RefFrames', 'NalLengthSize'];

const rows = (o: Record<string, unknown>, keys: string[]) =>
    keys.filter((k) => o[k] != null && o[k] !== '').map((k) => [k.replace(/([a-z])([A-Z])/g, '$1 $2'), String(o[k])] as const);

/** Full media info (container, every stream) of the item's sources. */
export function showMediaInfo(item: Entry): Promise<void> {
    return openLayer<void>((done) => {
        const [sources] = createResource(() =>
            Items_show({ path: { itemId: item.Id } }).then((r) => ('MediaSources' in r ? r.MediaSources : undefined) ?? []),
        );
        return (
            <Dialog title={item.Name} onClose={() => done()} footer={<button type="button" data-nav onClick={() => done()}>{t('common.close')}</button>}>
                <div class="grid max-h-[65vh] gap-4 overflow-y-auto text-sm">
                    <For each={sources()}>
                        {(s) => (
                            <div class="grid gap-2">
                                <Table title={s.Name ?? t('item.menu.media.source')} rows={[...rows(s, ['Path', 'Container', 'Size', 'Bitrate'])]} />
                                <For each={s.MediaStreams}>
                                    {(st: MediaStreamJson) => <Table title={`${st.Type} #${st.Index}`} rows={[...rows(st, SHOWN)]} />}
                                </For>
                                <button
                                    type="button"
                                    class="justify-self-start"
                                    data-nav
                                    onClick={() => void copyText(JSON.stringify(s, null, 2)).catch(() => undefined)}
                                >
                                    {t('item.menu.media.copy')}
                                </button>
                            </div>
                        )}
                    </For>
                    {sources()?.length === 0 && <p class="text-muted">{t('item.menu.media.none')}</p>}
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
