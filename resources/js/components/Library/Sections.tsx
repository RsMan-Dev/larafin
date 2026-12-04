import { createMemo, createResource, For } from 'solid-js';
import { api, FIELDS, IMAGE_QUERY, userId } from '../../api';
import type { BaseItem } from '../../types';
import Grid from '../Grid';
import Row from '../Row';
import { fail, list } from './state';

type Props = { view: BaseItem };

const rowShape = (view: BaseItem) => (view.CollectionType === 'music' ? 'square' : 'portrait');

export function Suggestions(props: Props) {
    const [resume] = createResource(() =>
        list(`/Users/${userId()}/Items/Resume`, { ParentId: props.view.Id, Limit: 12, Fields: FIELDS, ...IMAGE_QUERY }),
    );
    const [latest] = createResource(() =>
        api<BaseItem[]>(`/Users/${userId()}/Items/Latest`, {
            query: { ParentId: props.view.Id, Limit: 16, Fields: FIELDS, ...IMAGE_QUERY, GroupItems: true },
        }).catch((e) => (fail(e), [])),
    );

    return (
        <>
            <Row title="Reprendre" items={resume() ?? []} shape="backdrop" />
            <Row title="Derniers ajouts" items={latest() ?? []} shape={rowShape(props.view)} />
        </>
    );
}

/** One shelf of the library's items for a genre, titled with a link to the genre. */
function GenreRow(props: Props & { genre: BaseItem; types?: string }) {
    const [items] = createResource(() =>
        list(`/Users/${userId()}/Items`, {
            ParentId: props.view.Id,
            Recursive: true,
            IncludeItemTypes: props.types,
            Genres: props.genre.Name,
            SortBy: 'SortName',
            Limit: 12,
            Fields: FIELDS,
            ...IMAGE_QUERY,
        }),
    );

    return <Row title={props.genre.Name} href={`/web/items/${props.genre.Id}`} items={items() ?? []} shape={rowShape(props.view)} />;
}

export function Genres(props: Props & { types?: string }) {
    const [genres] = createResource(() => list('/Genres', { ParentId: props.view.Id }));

    return <For each={genres() ?? []}>{(genre) => <GenreRow view={props.view} types={props.types} genre={genre} />}</For>;
}

export function Studios(props: Props) {
    const [studios] = createResource(() => list('/Studios', { ParentId: props.view.Id }));

    return <Grid items={studios() ?? []} shape="backdrop" />;
}

export function Artists(props: Props) {
    const [artists] = createResource(() => list('/Artists/AlbumArtists', { ParentId: props.view.Id }));

    return <Grid items={artists() ?? []} shape="square" />;
}

const TODAY_MS = () => {
    const today = new Date();
    today.setHours(0, 0, 0, 0);
    return today.getTime();
};

/** « Aujourd'hui », « Demain », then « Lundi 8 déc. ». */
function dayLabel(key: string) {
    if (!key) return 'Date inconnue';
    const day = new Date(`${key}T00:00:00`);
    const diff = Math.round((day.getTime() - TODAY_MS()) / 864e5);
    if (diff === 0) return "Aujourd'hui";
    if (diff === 1) return 'Demain';
    const text = day.toLocaleDateString('fr-FR', { weekday: 'long', day: 'numeric', month: 'short' });
    return text[0].toUpperCase() + text.slice(1);
}

export function Upcoming(props: Props) {
    const [items] = createResource(() =>
        list('/Shows/Upcoming', { ParentId: props.view.Id, Fields: FIELDS, ...IMAGE_QUERY }),
    );
    const days = createMemo(() => {
        const groups = new Map<string, BaseItem[]>();
        for (const item of items() ?? []) {
            const key = item.PremiereDate ? new Date(item.PremiereDate).toLocaleDateString('en-CA') : '';
            groups.set(key, [...(groups.get(key) ?? []), item]);
        }
        return [...groups];
    });

    return (
        <For each={days()}>
            {([key, group]) => (
                <section class="mb-10">
                    <h2 class="mb-3 text-[1.4rem] font-semibold">{dayLabel(key)}</h2>
                    <Grid items={group} shape="backdrop" />
                </section>
            )}
        </For>
    );
}
