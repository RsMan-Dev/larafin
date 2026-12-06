import { For, Show } from 'solid-js';
import { Link } from 'inertia-adapter-solid';
import type { BaseItem } from '../../types';
import Sources from './Sources';

type Named = { Name: string; Id: string };
type Source = { Path?: string; Bitrate?: number };

const BOX = 'overflow-hidden rounded-[0.5rem] border border-line bg-panel/85';

/** Genre, crew and studio table, stream pickers, collapsible media info and external links. */
export default function Info(props: { item: BaseItem }) {
    const crew = (type: string): Named[] => (props.item.People ?? []).filter((p) => p.Type === type);
    const rows = (): [string, Named[]][] =>
        [
            [(props.item.GenreItems?.length ?? 0) > 1 ? 'Genres' : 'Genre', props.item.GenreItems ?? []],
            ['Artistes', ((props.item.AlbumArtists as Named[] | undefined) ?? [])],
            ['Réalisateur', crew('Director')],
            ['Scénaristes', crew('Writer')],
            ['Studios', props.item.Studios ?? []],
        ].filter(([, list]) => list.length > 0) as [string, Named[]][];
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
                <Show when={props.item.Type !== 'Person' && !props.item.IsFolder}>
                    <Sources item={props.item} />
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
