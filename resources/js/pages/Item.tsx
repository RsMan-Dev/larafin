import { createResource, createSignal, Match, onCleanup, onMount, Show, Switch } from 'solid-js';
import { api, detailBackdrop, imageUrl, itemCalls, userId } from '../api';
import AppShell from '../components/templates/AppShell';
import Cast from '../components/organisms/Item/Cast';
import { Albums, Children, Playlist, Related } from '../components/organisms/Item/Collection';
import Episodes from '../components/organisms/Item/Episodes';
import { Scenes, Schedule, Specials } from '../components/organisms/Item/Extras';
import Hero from '../components/organisms/Item/Hero';
import Info from '../components/organisms/Item/Info';
import { MoreFromArtist, Tracks } from '../components/organisms/Item/Music';
import Series from '../components/organisms/Item/Series';
import Shelf from '../components/molecules/Shelf';
import { installNav } from '../nav';
import type { BaseItem, CardShape, ItemsResult, UserData } from '../types';

const shapeOf = (type: string): CardShape =>
    type === 'Episode' ? 'backdrop' : type.startsWith('Music') ? 'square' : 'portrait';

/** Type-specific sections. */
function Kind(props: { item: BaseItem }) {
    const user = userId();

    return (
        <Switch>
            <Match when={props.item.Type === 'Series'}>
                <Series item={props.item} />
                <Schedule item={props.item} />
            </Match>
            <Match when={props.item.Type === 'Season'}>
                <Episodes item={props.item} />
            </Match>
            <Match when={props.item.Type === 'Episode'}>
                <Shelf
                    title="Autres épisodes de la saison"
                    path={`/Shows/${props.item.SeriesId}/Episodes`}
                    query={{ SeasonId: props.item.SeasonId ?? '', userId: user }}
                    shape="backdrop"
                />
            </Match>
            <Match when={props.item.Type === 'Person'}>
                <Related id={props.item.Id} by="PersonIds" />
            </Match>
            <Match when={props.item.Type === 'Genre'}>
                <Related id={props.item.Id} by="GenreIds" />
            </Match>
            <Match when={props.item.Type === 'Studio'}>
                <Related id={props.item.Id} by="StudioIds" />
            </Match>
            <Match when={props.item.Type === 'BoxSet'}>
                <Children id={props.item.Id} />
            </Match>
            <Match when={props.item.Type === 'Playlist'}>
                <Playlist id={props.item.Id} />
            </Match>
            <Match when={props.item.Type === 'MusicAlbum'}>
                <Tracks id={props.item.Id} />
            </Match>
            <Match when={props.item.Type === 'MusicArtist'}>
                <Albums id={props.item.Id} />
            </Match>
        </Switch>
    );
}

/** Loads one item and lays out its page; the page keys it by id so a new item starts clean. */
function Detail(props: { id: string }) {
    const calls = itemCalls(props.id);
    calls.similar.catch(() => undefined);
    let first: Promise<BaseItem> | null = calls.item;
    const [item, { mutate, refetch }] = createResource(() => {
        const pending = first ?? api<BaseItem>(`/Users/${userId()}/Items/${props.id}`);
        first = null;
        return pending;
    });
    const [error, setError] = createSignal('');
    const fail = (e: unknown) => setError(e instanceof Error ? e.message : String(e));
    const changed = (outcome: string) => (outcome === 'removed' ? history.back() : outcome === 'changed' ? void refetch() : undefined);
    const update = (data: UserData) => mutate((i) => i && { ...i, UserData: data });
    // A backdrop that fails to load falls back to the layout without one, as if the item had none.
    const [broken, setBroken] = createSignal(false);
    const backdrop = () => (broken() ? null : detailBackdrop(item()!));

    return (
        <Show when={item()} fallback={<p class="text-muted">{item.error ? String(item.error) : 'Chargement…'}</p>}>
            {(it) => (
                <>
                    <div class="fixed inset-0 -z-10 bg-gradient-to-b from-ink/60 to-ink" />
                    <Show when={error()}>
                        {(msg) => (
                            <p role="alert" class="mb-6 rounded-lg bg-red-950 px-4 py-3 text-sm text-red-200">
                                {msg()}
                            </p>
                        )}
                    </Show>
                    <div class="relative -mt-[5.5rem]">
                        <Show when={backdrop()}>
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
                        <Hero item={it()} backdrop={!!backdrop()} update={update} fail={fail} changed={changed} />
                    </div>
                    <Info item={it()} />
                    <Specials item={it()} />
                    <Scenes item={it()} />
                    <Cast people={(it().People ?? []).filter((p) => p.Type !== 'GuestStar')} />
                    <Cast title="Invités" people={(it().People ?? []).filter((p) => p.Type === 'GuestStar')} />
                    <Kind item={it()} />
                    <Show when={['MusicArtist', 'MusicAlbum', 'Audio'].includes(it().Type)}>
                        <MoreFromArtist item={it()} />
                    </Show>
                    <Shelf
                        title="Plus comme ceci"
                        path={`/Items/${it().Id}/Similar`}
                        query={{ userId: userId(), Limit: 12 }}
                        items={calls.similar}
                        shape={shapeOf(it().Type)}
                    />
                </>
            )}
        </Show>
    );
}

export default function Item(props: { id: string }) {
    onMount(() => onCleanup(installNav()));

    return (
        <AppShell back transparent>
            <Show when={props.id} keyed>
                {(id) => <Detail id={id} />}
            </Show>
        </AppShell>
    );
}
