import { createSignal, For, Show } from 'solid-js';
import type { JSX } from 'solid-js';
import type { MediaStreamJson } from '../../../api/types.gen';
import { isItem, type Entry } from '../../../lib/items';
import { t } from '../../../lib/i18n';

function Row(props: { label: string; children: JSX.Element }) {
    return (
        <label class="flex items-center space-x-[1rem] py-[0.4rem]">
            <span class="w-[6rem] shrink-0 font-semibold text-soft">{props.label}</span>
            {props.children}
        </label>
    );
}

/** Version, video, audio and subtitle pickers of the item's sources; the player reads them when it opens. */
export default function Sources(props: { item: Entry }) {
    const item = () => (isItem(props.item) ? props.item : undefined);
    const sources = () => item()?.MediaSources ?? [];
    const [at, setAt] = createSignal(0);
    const source = () => sources()[at()];
    const streams = (type: string) => (source()?.MediaStreams ?? item()?.MediaStreams ?? []).filter((s) => s.Type === type);
    const label = (s: MediaStreamJson) => s.DisplayTitle ?? s.Codec?.toUpperCase() ?? String(s.Index);

    return (
        <>
            {
        streams('Video').length + streams('Audio').length + streams('Subtitle').length > 0 && (
            <div class="surface overflow-hidden p-[1rem] text-sm">
                {sources().length > 1 && (
                    <Row label={t('item.details.sources.version')}>
                        <select
                            name="MediaSourceId"
                            data-item={props.item.Id}
                            class="min-w-0 flex-1"
                            onChange={(e) => setAt(e.currentTarget.selectedIndex)}
                        >
                            <For each={sources()}>{(s) => <option value={s.Id}>{s.Name}</option>}</For>
                        </select>
                    </Row>
                )}
                {streams('Video').length > 0 && (
                    <Row label={t('item.details.sources.video')}>
                        <span class="min-w-0 flex-1 text-muted">{streams('Video').map(label).join(', ')}</span>
                    </Row>
                )}
                {streams('Audio').length > 0 && (
                    <Row label={t('item.details.sources.audio')}>
                        {/* A single track is no choice: plain text, not a picker that looks usable. */}
                        <Show when={streams('Audio').length > 1} fallback={<span class="min-w-0 flex-1 text-muted">{label(streams('Audio')[0])}</span>}>
                            <select name="AudioStreamIndex" data-item={props.item.Id} class="min-w-0 flex-1">
                                <For each={streams('Audio')}>
                                    {(s) => (
                                        <option value={s.Index ?? undefined} selected={s.Index === source()?.DefaultAudioStreamIndex}>
                                            {label(s)}
                                        </option>
                                    )}
                                </For>
                            </select>
                        </Show>
                    </Row>
                )}
                {streams('Subtitle').length > 0 && (
                    <Row label={t('item.details.sources.subtitles')}>
                        <select name="SubtitleStreamIndex" data-item={props.item.Id} class="min-w-0 flex-1">
                            <option value="" selected={(source()?.DefaultSubtitleStreamIndex ?? -1) === -1}>
                                {t('item.details.sources.off')}
                            </option>
                            <For each={streams('Subtitle')}>
                                {(s) => (
                                    <option value={s.Index ?? undefined} selected={s.Index === source()?.DefaultSubtitleStreamIndex}>
                                        {label(s)}
                                    </option>
                                )}
                            </For>
                        </select>
                    </Row>
                )}
            </div>
        )
            }
        </>
    );
}
