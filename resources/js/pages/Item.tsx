import { router } from '../lib/inertia';
import { createMemo, createResource, createSignal, onCleanup, onMount, Show, type JSX } from 'solid-js';
import { userId } from '../lib/api';
import { Browse_similar } from '../api/apis/Browse';
import { detailBackdrop, isItem, type Entry } from '../lib/items';
import { Items_showForUser } from '../api/apis/Items';
import { Shows_episodes } from '../api/apis/Shows';
import AppShell from '../components/templates/AppShell';
import Cast from '../components/organisms/Item/Cast';
import { Albums, Children, Playlist, Related } from '../components/organisms/Item/Collection';
import Episodes from '../components/organisms/Item/Episodes';
import { Schedule, Specials } from '../components/organisms/Item/Extras';
import Hero from '../components/organisms/Item/Hero';
import Info from '../components/organisms/Item/Info';
import { MoreFromArtist, Tracks } from '../components/organisms/Item/Music';
import Series from '../components/organisms/Item/Series';
import Alert from '../components/atoms/Alert';
import Shelf from '../components/molecules/Shelf';
import { installNav } from '../input/nav';
import Slot from '../extensions/Slot';
import { t } from '../lib/i18n';

/** The calls this page starts first. */
const itemCalls = (itemId: string) => ({
    item: Items_showForUser({ path: { userId: userId(), itemId } }) as Promise<Entry>,
    similar: Browse_similar({ path: { itemId }, query: { limit: 12 } }),
});
type Calls = ReturnType<typeof itemCalls>;
type Sent = { item?: Entry; similar?: Awaited<Calls['similar']> };

// Calls a link's intent started, taken by the page they were for within 5 s.
const preloads = new Map<string, Calls>();

// The Item-only view of an entry: seasons, episodes, media sources and streams exist on items alone.
const media = (entry: Entry) => (isItem(entry) ? entry : undefined);

/** Type-specific sections. */
function Kind(props: { item: Entry }) {

    const type = createMemo(() => props.item.Type);
    const kinds: Record<string, () => JSX.Element> = {
        Series: () => (
            <Show when={media(props.item)}>
                {(m) => (
                    <>
                        <Series item={m()} />
                        <Schedule item={m()} />
                    </>
                )}
            </Show>
        ),
        Season: () => <Show when={media(props.item)}>{(m) => <Episodes item={m()} />}</Show>,
        Episode: () => (
            <Shelf
                title={t('item.page.moreEpisodes')}
                load={() => Shows_episodes({ path: { seriesId: media(props.item)?.SeriesId ?? '' }, query: { seasonId: media(props.item)?.SeasonId ?? '' } })}
                shape="backdrop"
            />
        ),
        Person: () => <Related id={props.item.Id} by="PersonIds" />,
        Genre: () => <Related id={props.item.Id} by="GenreIds" />,
        Studio: () => <Related id={props.item.Id} by="StudioIds" />,
        BoxSet: () => <Children id={props.item.Id} />,
        Playlist: () => <Playlist id={props.item.Id} />,
        MusicAlbum: () => <Tracks id={props.item.Id} />,
        MusicArtist: () => <Albums id={props.item.Id} />,
    };
    return <>{kinds[type()]?.()}</>;
}

/** Loads one item and lays out its page; the page keys it by id so a new item starts clean. */
function Detail(props: { id: string; sent?: Sent }) {
    const sent = props.sent;
    const calls = sent?.item && sent.similar ? { item: Promise.resolve(sent.item), similar: Promise.resolve(sent.similar) } : preloads.get(props.id) ?? itemCalls(props.id);
    preloads.delete(props.id);
    calls.similar.catch(() => undefined);
    let first: Promise<Entry> | null = calls.item;
    const [item, { mutate, refetch }] = createResource(() => {
        const pending = first ?? Items_showForUser({ path: { userId: userId(), itemId: props.id } });
        first = null;
        return pending;
    });
    const [error, setError] = createSignal('');
    // A backdrop that fails to load falls back to the layout without one, as if the item had none.
    const [broken, setBroken] = createSignal(false);
    const backdrop = (it: Entry) => (broken() ? null : detailBackdrop(it));

    return (
        <Show when={item()} fallback={<p class="text-muted">{item.error ? String(item.error) : t('common.loading')}</p>}>
            {(it) => (
                <>
                    <div class="fixed inset-0 -z-10 bg-gradient-to-b from-ink/60 to-ink" />
                    <Alert text={error()} />
                    <div class="relative -mt-[5.5rem]">
                        <Show when={backdrop(it())}>
                            {(src) => (
                                <img
                                    src={src()}
                                    alt=""
                                    onError={() => setBroken(true)}
                                    class="anim-backdrop absolute left-[-3.3vw] top-0 h-[59vh] w-[calc(100%+6.6vw)] max-w-none object-cover"
                                    style={{ 'mask-image': 'linear-gradient(to bottom, #000 50%, transparent)' }}
                                />
                            )}
                        </Show>
                        <Hero
                            item={it()}
                            backdrop={!!backdrop(it())}
                            update={(data) => mutate((i) => i && { ...i, UserData: data })}
                            fail={(e) => setError(e instanceof Error ? e.message : String(e))}
                            changed={(outcome) => (outcome === 'removed' ? router.back() : outcome === 'changed' ? void refetch() : undefined)}
                        />
                    </div>
                    <Info item={it()} />
                    <Show when={media(it())}>
                        {(m) => (
                            <>
                                <Specials item={m()} />
                            </>
                        )}
                    </Show>
                    <Cast people={(media(it())?.People ?? []).filter((p) => p.Type !== 'GuestStar')} />
                    <Cast title={t('item.page.guests')} people={(media(it())?.People ?? []).filter((p) => p.Type === 'GuestStar')} />
                    <Kind item={it()} />
                    {['MusicArtist', 'MusicAlbum', 'Audio'].includes(it().Type) && <MoreFromArtist item={it()} />}
                    <Shelf title={t('item.page.similar')} load={() => calls.similar} shape={it().Type === 'Episode' ? 'backdrop' : it().Type.startsWith('Music') ? 'square' : 'portrait'} />
                    <Slot name="item.sections" ctx={it()} />
                </>
            )}
        </Show>
    );
}

export default function Item(props: { id: string; sent?: Sent }) {
    onMount(() => onCleanup(installNav()));

    return (
        <AppShell back transparent>
            <Show when={props.id} keyed>
                {(id) => <Detail id={id} sent={props.sent} />}
            </Show>
        </AppShell>
    );
}

Item.preload = (id: string) => {
    if (preloads.has(id)) return;
    const calls = itemCalls(id);
    calls.item.catch(() => preloads.delete(id));
    preloads.set(id, calls);
    setTimeout(() => preloads.delete(id), 5000);
};
