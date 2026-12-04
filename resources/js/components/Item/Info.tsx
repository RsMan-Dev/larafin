import { For, Show } from 'solid-js';
import { Link } from 'inertia-adapter-solid';
import type { BaseItem } from '../../types';

type Named = { Name: string; Id: string };
type Stream = NonNullable<BaseItem['MediaStreams']>[number];
type Source = { Path?: string; Bitrate?: number; DefaultAudioStreamIndex?: number; DefaultSubtitleStreamIndex?: number };

const BOX = 'overflow-hidden rounded-[0.5rem] border border-line bg-panel/85';

/** A stream picker: one option per stream, labelled with its DisplayTitle. */
function Picker(props: { label: string; list: Stream[]; none?: boolean; name?: string; item?: string; selected?: number }) {
    return (
        <Show when={props.list.length > 0}>
            <label class="flex items-center space-x-[1rem] py-[0.4rem]">
                <span class="w-[6rem] shrink-0 font-semibold text-soft">{props.label}</span>
                {/* Jellyfin shows a picker only when there is a choice */}
                <Show
                    when={props.list.length > 1 || props.none}
                    fallback={
                        <span class="min-w-0 flex-1 px-3 py-2 text-soft">
                            {props.list[0]?.DisplayTitle ?? props.list[0]?.Codec}
                        </span>
                    }
                >
                    <select name={props.name} data-item={props.item} class="min-w-0 flex-1 rounded-lg bg-raised px-3 py-2 text-soft">
                        <Show when={props.none}>
                            <option value="">Aucun</option>
                        </Show>
                        <For each={props.list}>
                            {(s) => (
                                <option value={s.Index} selected={s.Index === props.selected}>
                                    {s.DisplayTitle ?? s.Codec}
                                </option>
                            )}
                        </For>
                    </select>
                </Show>
            </label>
        </Show>
    );
}

/** Genre, crew and studio table, stream pickers, collapsible media info and external links. */
export default function Info(props: { item: BaseItem }) {
    const crew = (type: string): Named[] => (props.item.People ?? []).filter((p) => p.Type === type);
    const rows = (): [string, Named[]][] =>
        [
            [(props.item.GenreItems?.length ?? 0) > 1 ? 'Genres' : 'Genre', props.item.GenreItems ?? []],
            ['Réalisateur', crew('Director')],
            ['Scénaristes', crew('Writer')],
            ['Studios', props.item.Studios ?? []],
        ].filter(([, list]) => list.length > 0) as [string, Named[]][];
    const streams = (type: string) => (props.item.MediaStreams ?? []).filter((s) => s.Type === type);
    const source = (): Source => (props.item.MediaSources?.[0] ?? {}) as Source;
    const mbps = () => {
        const bitrate = source().Bitrate ?? 0;
        return bitrate ? `${(bitrate / 1_000_000).toFixed(1)} Mb/s` : '—';
    };
    const birth = () =>
        props.item.PremiereDate ? new Date(props.item.PremiereDate).toLocaleDateString('fr-FR') : null;
    const place = () => (props.item.ProductionLocations as string[] | undefined)?.join(', ');

    return (
        <section class="mb-10 mt-4 grid gap-6">
            <Show when={props.item.Type === 'Person'}>
                <div class="text-soft">
                    <Show when={birth()}>{(b) => <p>Né(e) le {b()}</p>}</Show>
                    <Show when={place()}>
                        {(p) => (
                            <p>
                                Lieu de naissance : <span class="font-semibold">{p()}</span>
                            </p>
                        )}
                    </Show>
                </div>
            </Show>
            <Show when={props.item.ExternalUrls?.length}>
                <div class="flex flex-wrap -ml-2 -mb-2 *:ml-2 *:mb-2">
                    <For each={props.item.ExternalUrls}>
                        {(l) => (
                            <a
                                href={l.Url}
                                target="_blank"
                                rel="noopener"
                                class="focusable rounded-[0.33rem] bg-raised px-[0.4rem] py-[0.1rem] text-[0.92rem] font-semibold text-soft mb-2"
                                data-nav
                            >
                                {l.Name}
                            </a>
                        )}
                    </For>
                </div>
            </Show>
            <div class="grid gap-[1.5rem] md:grid-cols-2">
                <Show when={rows().length > 0}>
                    <div class={`${BOX} text-sm`}>
                        <For each={rows()}>
                            {([label, list]) => (
                                <div class="flex justify-between space-x-4 border-b border-line px-[0.9rem] py-[0.5rem] last:border-b-0">
                                    <span class="font-semibold text-soft">{label}</span>
                                    <span class="text-right text-muted">
                                        <For each={list}>
                                            {(x, i) => (
                                                <>
                                                    {i() > 0 ? ', ' : ''}
                                                    <Link
                                                        href={`/web/items/${x.Id}`}
                                                        class="focusable rounded"
                                                        data-nav
                                                    >
                                                        {x.Name}
                                                    </Link>
                                                </>
                                            )}
                                        </For>
                                    </span>
                                </div>
                            )}
                        </For>
                    </div>
                </Show>
                <Show when={props.item.MediaStreams?.length}>
                    <div class={`${BOX} grid p-[1rem] text-sm`}>
                        <Picker label="Flux vidéo" list={streams('Video')} />
                        <Picker label="Flux audio" list={streams('Audio')} name="AudioStreamIndex" item={props.item.Id} selected={source().DefaultAudioStreamIndex} />
                        <Picker label="Sous-titres" list={streams('Subtitle')} none name="SubtitleStreamIndex" item={props.item.Id} selected={source().DefaultSubtitleStreamIndex} />
                    </div>
                </Show>
            </div>
            <Show when={props.item.MediaSources?.length}>
                <details class={`${BOX} px-4 py-3 text-sm`}>
                    <summary class="focusable cursor-pointer rounded font-semibold" data-nav>
                        Infos média
                    </summary>
                    <dl class="mt-3 grid grid-cols-[auto_1fr] gap-x-6 gap-y-1">
                        <dt class="text-muted">Conteneur</dt>
                        <dd>{props.item.Container ?? '—'}</dd>
                        <dt class="text-muted">Chemin</dt>
                        <dd class="break-all">{source().Path ?? 'Absent'}</dd>
                        <dt class="text-muted">Débit</dt>
                        <dd>{mbps()}</dd>
                        <dt class="text-muted">Résolution</dt>
                        <dd>
                            {props.item.Width && props.item.Height ? `${props.item.Width} × ${props.item.Height}` : '—'}
                        </dd>
                        <dt class="text-muted">Codecs</dt>
                        <dd>
                            {(props.item.MediaStreams ?? [])
                                .map((s) => s.Codec)
                                .filter(Boolean)
                                .join(', ') || '—'}
                        </dd>
                    </dl>
                </details>
            </Show>
        </section>
    );
}
