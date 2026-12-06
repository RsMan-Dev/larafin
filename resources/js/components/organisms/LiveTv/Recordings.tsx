import { For, createResource } from 'solid-js';
import { FIELDS, IMAGE_QUERY } from '../../../lib/api';
import type { BaseItem } from '../../../types';
import Row from '../../molecules/Row';
import { list } from './data';

const SECTIONS: [string, string, Record<string, boolean>][] = [
    ['Enregistrements en cours', 'backdrop', { IsInProgress: true }],
    ['Épisodes', 'backdrop', { IsSeries: true, IsInProgress: false }],
    ['Films', 'portrait', { IsMovie: true, IsInProgress: false }],
    ['Sport', 'backdrop', { IsSports: true, IsInProgress: false }],
    ['Enfants', 'backdrop', { IsKids: true, IsInProgress: false }],
];

function Shelf(props: { title: string; shape: string; query: Record<string, boolean>; path?: string }) {
    const [items] = createResource(() => list<BaseItem>(props.path ?? '/LiveTv/Recordings', { Fields: FIELDS, ...IMAGE_QUERY, EnableTotalRecordCount: false, ...props.query }));
    return <Row title={props.title} items={items() ?? []} shape={props.shape as 'backdrop' | 'portrait'} />;
}

/** The "Enregistrements" tab: what records now, the recordings by kind, and the recording folders. */
export default function Recordings() {
    return (
        <>
            <For each={SECTIONS}>{([title, shape, query]) => <Shelf title={title} shape={shape} query={query} />}</For>
            <Shelf title="Dossiers d'enregistrement" shape="backdrop" query={{}} path="/LiveTv/Recordings/Folders" />
        </>
    );
}
