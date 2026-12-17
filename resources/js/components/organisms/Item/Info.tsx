import { For, Show } from 'solid-js';
import { Link } from '../../../lib/inertia';
import { isItem, type Entry } from '../../../lib/items';
import { t, date } from '../../../lib/i18n';
import Sources from './Sources';

type Named = { Name: string; Id?: string | null };

/** Genre, crew and studio table, stream pickers, collapsible media info and external links. */
export default function Info(props: { item: Entry }) {
    // Only items carry the media fields; a person or a collection shows none of them.
    const item = () => (isItem(props.item) ? props.item : undefined);
    const sources = () => item()?.MediaSources ?? [];
    const crew = (type: string): Named[] => (item()?.People ?? []).filter((p) => p.Type === type);
    const rows = (): [string, Named[]][] => {
        const all: [string, Named[]][] = [
            [t('item.details.info.genre', { count: item()?.GenreItems?.length ?? 0 }), item()?.GenreItems ?? []],
            [t('item.details.info.albumArtists'), item()?.AlbumArtists ?? []],
            [t('item.details.info.director'), crew('Director')],
            [t('item.details.info.writers'), crew('Writer')],
            [t('item.details.info.studios'), item()?.Studios ?? []],
        ];
        return all.filter(([, list]) => list.length > 0);
    };
    const source = () => sources()[0];
    const mbps = () => {
        const bitrate = source()?.Bitrate ?? 0;
        return bitrate ? `${(bitrate / 1_000_000).toFixed(1)} Mb/s` : '—';
    };
    const size = () => {
        const i = item();
        return i?.Width && i?.Height ? `${i.Width} × ${i.Height}` : '—';
    };
    const birth = () => {
        const born = item()?.PremiereDate;
        return born ? date(born) : null;
    };
    const place = () => item()?.ProductionLocations?.join(', ');

    return (
        <section class="mb-10 mt-4 grid gap-6">
            {props.item.Type === 'Person' && (
                <div class="text-soft">
                    <Show when={birth()}>{(b) => <p>{t('item.details.info.bornOn', { date: b() })}</p>}</Show>
                    <Show when={place()}>
                        {(p) => (
                            <p>
                                {t('item.details.info.birthPlace')} <span class="font-semibold">{p()}</span>
                            </p>
                        )}
                    </Show>
                </div>
            )}
            <Show when={item()?.ExternalUrls?.length}>
                <p class="text-muted text-sm">
                    <For each={item()?.ExternalUrls}>
                        {(l, i) => (
                            <>
                                {i() > 0 && ' · '}
                                <a
                                    href={l.Url}
                                    target="_blank"
                                    rel="noopener"
                                    class="focusable hover:text-soft focus:text-soft"
                                    data-nav
                                >
                                    {l.Name}
                                </a>
                            </>
                        )}
                    </For>
                </p>
            </Show>
            {/* items-start: a short table must not stretch to the stream pickers' height. */}
            <div class="grid items-start gap-6 md:grid-cols-2">
                {rows().length > 0 && (
                    <dl class="grid gap-y-1.5 text-sm">
                        <For each={rows()}>
                            {([label, list]) => (
                                <div class="flex items-baseline">
                                    <dt class="w-28 shrink-0 text-muted">{label}</dt>
                                    <dd class="min-w-0">
                                        <For each={list}>
                                            {(x, i) => (
                                                <>
                                                    {i() > 0 && ', '}
                                                    <Link
                                                        href={`/web/items/${x.Id ?? ''}`}
                                                        class="focusable hover:text-accent"
                                                        data-nav
                                                    >
                                                        {x.Name}
                                                    </Link>
                                                </>
                                            )}
                                        </For>
                                    </dd>
                                </div>
                            )}
                        </For>
                    </dl>
                )}
                {props.item.Type !== 'Person' && !item()?.IsFolder && <Sources item={props.item} />}
            </div>
            <Show when={sources().length}>
                <details class="surface overflow-hidden px-4 py-3 text-sm">
                    <summary class="focusable cursor-pointer rounded font-semibold" data-nav>
                        {t('item.details.info.mediaInfo')}
                    </summary>
                    <dl class="mt-3 grid grid-cols-[auto_1fr] gap-x-6 gap-y-1">
                        <dt class="text-muted">{t('item.details.info.container')}</dt>
                        <dd>{item()?.Container ?? '—'}</dd>
                        <dt class="text-muted">{t('item.details.info.path')}</dt>
                        <dd class="break-all">{source()?.Path ?? t('item.details.info.absent')}</dd>
                        <dt class="text-muted">{t('item.details.info.bitrate')}</dt>
                        <dd>{mbps()}</dd>
                        <dt class="text-muted">{t('item.details.info.resolution')}</dt>
                        <dd>{size()}</dd>
                        <dt class="text-muted">{t('item.details.info.codecs')}</dt>
                        <dd>
                            {(item()?.MediaStreams ?? [])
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
