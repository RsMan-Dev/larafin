import { createSignal, For, Show } from 'solid-js';
import type { JSX } from 'solid-js';
import type { BaseItem } from '../../../types';

type Stream = NonNullable<BaseItem['MediaStreams']>[number];
type Source = { Id: string; Name?: string; MediaStreams?: Stream[]; DefaultAudioStreamIndex?: number; DefaultSubtitleStreamIndex?: number };


function Row(props: { label: string; children: JSX.Element }) {
    return (
        <label class="flex items-center space-x-[1rem] py-[0.4rem]">
            <span class="w-[6rem] shrink-0 font-semibold text-soft">{props.label}</span>
            {props.children}
        </label>
    );
}

/** Version, video, audio and subtitle pickers of the item's sources; the player reads them when it opens. */
export default function Sources(props: { item: BaseItem }) {
    const sources = () => (props.item.MediaSources ?? []) as Source[];
    const [at, setAt] = createSignal(0);
    const source = (): Source => sources()[at()] ?? { Id: props.item.Id, MediaStreams: props.item.MediaStreams };
    const streams = (type: string) => (source().MediaStreams ?? props.item.MediaStreams ?? []).filter((s) => s.Type === type);
    const label = (s: Stream) => s.DisplayTitle ?? s.Codec?.toUpperCase() ?? String(s.Index);

    return (
        <Show when={streams('Video').length + streams('Audio').length + streams('Subtitle').length > 0}>
            <div class="surface overflow-hidden p-[1rem] text-sm">
                <Show when={sources().length > 1}>
                    <Row label="Version">
                        <select
                            name="MediaSourceId"
                            data-item={props.item.Id}
                            class="field min-w-0 flex-1"
                            onChange={(e) => setAt(e.currentTarget.selectedIndex)}
                        >
                            <For each={sources()}>{(s) => <option value={s.Id}>{s.Name}</option>}</For>
                        </select>
                    </Row>
                </Show>
                <Show when={streams('Video').length}>
                    <Row label="Flux vidéo">
                        <select class="field min-w-0 flex-1" disabled>
                            <For each={streams('Video')}>{(s) => <option>{label(s)}</option>}</For>
                        </select>
                    </Row>
                </Show>
                <Show when={streams('Audio').length}>
                    <Row label="Flux audio">
                        <select name="AudioStreamIndex" data-item={props.item.Id} class="field min-w-0 flex-1" disabled={streams('Audio').length < 2}>
                            <For each={streams('Audio')}>
                                {(s) => (
                                    <option value={s.Index} selected={s.Index === source().DefaultAudioStreamIndex}>
                                        {label(s)}
                                    </option>
                                )}
                            </For>
                        </select>
                    </Row>
                </Show>
                <Show when={streams('Subtitle').length}>
                    <Row label="Sous-titres">
                        <select name="SubtitleStreamIndex" data-item={props.item.Id} class="field min-w-0 flex-1">
                            <option value="" selected={(source().DefaultSubtitleStreamIndex ?? -1) === -1}>
                                Désactivés
                            </option>
                            <For each={streams('Subtitle')}>
                                {(s) => (
                                    <option value={s.Index} selected={s.Index === source().DefaultSubtitleStreamIndex}>
                                        {label(s)}
                                    </option>
                                )}
                            </For>
                        </select>
                    </Row>
                </Show>
            </div>
        </Show>
    );
}
